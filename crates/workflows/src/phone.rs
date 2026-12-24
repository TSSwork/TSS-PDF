use crate::WorkflowError;
use chrono::{DateTime, Duration, Utc};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision};
use tss_core::{ActionKind, JobTempDir, TempJobStore, atomic_commit_file};
use tss_i18n::{Language, TextKey, t};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhoneSessionState {
    WaitingForUpload,
    ReceivedAndStaged {
        display_filename: String,
        staged_path: PathBuf,
        size_bytes: u64,
    },
    Cancelled,
    Expired,
}

/// Short-lived, one-use local receiver for Receive PDF from phone.
/// Enforces single active upload, upload size limit, replay rejection, and sanitized storage paths.
pub struct PhoneReceiveSession {
    pub computer_name: String,
    pub token: String,
    pub language: Language,
    pub expires_at: DateTime<Utc>,
    pub max_upload_bytes: usize,
    pub bind_addr: SocketAddr,
    pub temp_dir: JobTempDir,
    consumed: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    state: Arc<Mutex<PhoneSessionState>>,
    listener: Option<TcpListener>,
}

impl PhoneReceiveSession {
    pub fn start(
        computer_name: String,
        language: Language,
        ttl_seconds: i64,
        max_upload_bytes: usize,
        temp_store: &TempJobStore,
    ) -> Result<Self, WorkflowError> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(tss_core::CoreError::from)?;
        let bind_addr = listener.local_addr().map_err(tss_core::CoreError::from)?;
        let temp_dir = temp_store.create_job_dir("phone-receive")?;
        let token = Uuid::new_v4().simple().to_string();
        Ok(Self {
            computer_name,
            token,
            language,
            expires_at: Utc::now() + Duration::seconds(ttl_seconds),
            max_upload_bytes,
            bind_addr,
            temp_dir,
            consumed: Arc::new(AtomicBool::new(false)),
            cancelled: Arc::new(AtomicBool::new(false)),
            state: Arc::new(Mutex::new(PhoneSessionState::WaitingForUpload)),
            listener: Some(listener),
        })
    }

    pub fn qr_url(&self, https_origin: Option<&str>) -> String {
        match https_origin {
            Some(origin) => format!("{origin}/upload/{}", self.token),
            None => format!("http://{}/upload/{}", self.bind_addr, self.token),
        }
    }

    pub fn render_phone_upload_page(&self) -> String {
        let choose = t(self.language, TextKey::PhoneChoosePdf);
        let send = t(self.language, TextKey::PhoneSendPdf);
        format!(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title></head>\
             <body><h1>{}</h1><form method=\"POST\" action=\"/upload/{}\">\
             <label>{}</label><input type=\"file\" accept=\"application/pdf\" name=\"file\">\
             <button type=\"submit\">{}</button></form></body></html>",
            self.computer_name, self.computer_name, self.token, choose, send
        )
    }

    /// Handles a single incoming HTTP request synchronously (for deterministic testing and worker threads).
    pub fn handle_one_connection(&self) -> Result<u16, WorkflowError> {
        let Some(listener) = &self.listener else {
            return Err(WorkflowError::InvalidOperation(
                "receiver already stopped".to_string(),
            ));
        };
        let (mut stream, _) = listener.accept().map_err(tss_core::CoreError::from)?;
        Ok(self.process_stream(&mut stream))
    }

    /// Creates a cloneable background acceptor that serves GET (upload form) and one POST upload
    /// until an upload is received, the session is cancelled, or the TTL expires.
    pub fn start_background_acceptor(&self) -> Result<PhoneAcceptor, WorkflowError> {
        let Some(listener) = &self.listener else {
            return Err(WorkflowError::InvalidOperation(
                "receiver already stopped".to_string(),
            ));
        };
        let cloned = listener.try_clone().map_err(tss_core::CoreError::from)?;
        cloned
            .set_nonblocking(true)
            .map_err(tss_core::CoreError::from)?;
        Ok(PhoneAcceptor {
            listener: cloned,
            computer_name: self.computer_name.clone(),
            token: self.token.clone(),
            language: self.language,
            expires_at: self.expires_at,
            max_upload_bytes: self.max_upload_bytes,
            temp_dir_path: self.temp_dir.path.clone(),
            consumed: Arc::clone(&self.consumed),
            cancelled: Arc::clone(&self.cancelled),
            state: Arc::clone(&self.state),
        })
    }

    fn process_stream(&self, stream: &mut TcpStream) -> u16 {
        let mut buf = vec![0u8; self.max_upload_bytes + 8192];
        let mut total = 0usize;
        let mut header_end = None;
        let mut content_length = 0usize;

        while total < buf.len() {
            match stream.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if header_end.is_none()
                        && let Some(pos) = find_header_end(&buf[..total])
                    {
                        header_end = Some(pos);
                        let headers = String::from_utf8_lossy(&buf[..pos]);
                        content_length = parse_content_length(&headers).unwrap_or(0);
                    }
                    if let Some(hend) = header_end
                        && total >= hend + content_length
                    {
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        let Some(hend) = header_end else {
            write_http_response(stream, 400, "Bad Request");
            return 400;
        };
        let header_str = String::from_utf8_lossy(&buf[..hend]);
        let first_line = header_str.lines().next().unwrap_or("");
        let mut parts = first_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let path = parts.next().unwrap_or("");
        let expected_path = format!("/upload/{}", self.token);

        if path != expected_path {
            write_http_response(stream, 404, "Not Found");
            return 404;
        }
        if self.cancelled.load(Ordering::SeqCst) || Utc::now() > self.expires_at {
            if Utc::now() > self.expires_at {
                *self.state.lock().unwrap() = PhoneSessionState::Expired;
            }
            write_http_response(stream, 410, "Session expired or cancelled");
            return 410;
        }

        if method == "GET" {
            let page = self.render_phone_upload_page();
            write_http_response(stream, 200, &page);
            return 200;
        }

        if method != "POST" {
            write_http_response(stream, 405, "Method Not Allowed");
            return 405;
        }

        if content_length > self.max_upload_bytes {
            write_http_response(stream, 413, "File too large");
            return 413;
        }

        // Atomic one-use consumption: rejects replay and concurrent uploads immediately.
        if self.consumed.swap(true, Ordering::SeqCst) {
            write_http_response(stream, 409, "Upload session already used");
            return 409;
        }

        let body = &buf[hend..total.min(hend + content_length)];
        if body.len() < content_length {
            // Interrupted transfer: do not stage or enter Document Checks.
            write_http_response(stream, 400, "Transfer interrupted");
            return 400;
        }

        // Sender filename is display-only, never used as a storage path!
        let display_name =
            parse_display_filename(&header_str).unwrap_or_else(|| "phone-upload.pdf".to_string());
        let staged_path = self.temp_dir.file_path("staged-upload.bin");
        if fs::write(&staged_path, body).is_err() {
            write_http_response(stream, 500, "Storage error");
            return 500;
        }

        *self.state.lock().unwrap() = PhoneSessionState::ReceivedAndStaged {
            display_filename: display_name,
            staged_path,
            size_bytes: body.len() as u64,
        };

        let ack = t(self.language, TextKey::PhoneSentToComputer);
        write_http_response(stream, 200, ack);
        200
    }

    pub fn state(&self) -> PhoneSessionState {
        self.state.lock().unwrap().clone()
    }

    /// Runs Document Checks on the staged upload.
    /// `AddToLibrary` requires a completed eligible check (no incomplete override allowed).
    /// `OpenInOrganize` permits a one-time incomplete confirmation.
    pub fn check_staged<S: MalwareScanner>(
        &self,
        catalog: Option<&mut Catalog>,
        checker: &DocumentChecker<S>,
        action: ActionKind,
        confirmation: Option<&OneTimeConfirmation>,
    ) -> Result<OpeningDecision, WorkflowError> {
        let staged_path = match self.state() {
            PhoneSessionState::ReceivedAndStaged { staged_path, .. } => staged_path,
            _ => {
                return Err(WorkflowError::InvalidOperation(
                    "no completed phone upload staged".to_string(),
                ));
            }
        };
        Ok(checker.check_for_action(catalog, &staged_path, action, confirmation)?)
    }

    /// Saves the received original bytes into the Library destination after a completed clean check.
    pub fn add_to_library<S: MalwareScanner>(
        &self,
        catalog: Option<&mut Catalog>,
        checker: &DocumentChecker<S>,
        dest: &Path,
    ) -> Result<(), WorkflowError> {
        let decision = self.check_staged(catalog, checker, ActionKind::AddToLibrary, None)?;
        match decision {
            OpeningDecision::Permitted {
                input,
                opened_without_completed_check: false,
                ..
            } => {
                atomic_commit_file(&input.snapshot_path, dest, &[])?;
                Ok(())
            }
            OpeningDecision::BlockedThreat {
                original_path,
                threat_name,
            } => Err(WorkflowError::ThreatBlocked {
                path: original_path,
                threat_name,
            }),
            OpeningDecision::NeedsConfirmation { input, action, .. } => {
                Err(WorkflowError::ConfirmationRequired {
                    path: input.original_path,
                    sha256: input.identity.sha256,
                    action: action.label(),
                })
            }
            OpeningDecision::RejectedUnsupported {
                original_path,
                reason,
            } => Err(WorkflowError::UnsupportedInput {
                path: original_path,
                reason,
            }),
            OpeningDecision::Permitted { .. } => Err(WorkflowError::InvalidOperation(
                "Add to library requires a completed eligible check".to_string(),
            )),
        }
    }

    pub fn cancel_and_cleanup(mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        *self.state.lock().unwrap() = PhoneSessionState::Cancelled;
        self.listener.take();
        self.temp_dir.cleanup();
    }
}

/// Owned, `Send`-safe background HTTP listener for a `PhoneReceiveSession`.
pub struct PhoneAcceptor {
    listener: TcpListener,
    computer_name: String,
    token: String,
    language: Language,
    expires_at: DateTime<Utc>,
    max_upload_bytes: usize,
    temp_dir_path: PathBuf,
    consumed: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    state: Arc<Mutex<PhoneSessionState>>,
}

impl PhoneAcceptor {
    /// Runs until a valid PDF is received, the session is cancelled, or it expires.
    pub fn run_until_done(self) -> PhoneSessionState {
        loop {
            if self.cancelled.load(Ordering::SeqCst) {
                return PhoneSessionState::Cancelled;
            }
            if Utc::now() > self.expires_at {
                let mut st = self.state.lock().unwrap();
                if matches!(*st, PhoneSessionState::WaitingForUpload) {
                    *st = PhoneSessionState::Expired;
                }
                return st.clone();
            }
            if self.consumed.load(Ordering::SeqCst) {
                return self.state.lock().unwrap().clone();
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
                    self.process_stream(&mut stream);
                    if self.consumed.load(Ordering::SeqCst) {
                        return self.state.lock().unwrap().clone();
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(_) => {
                    return self.state.lock().unwrap().clone();
                }
            }
        }
    }

    fn process_stream(&self, stream: &mut TcpStream) {
        let mut buf = vec![0u8; self.max_upload_bytes + 8192];
        let mut total = 0usize;
        let mut header_end = None;
        let mut content_length = 0usize;

        while total < buf.len() {
            match stream.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if header_end.is_none()
                        && let Some(pos) = find_header_end(&buf[..total])
                    {
                        header_end = Some(pos);
                        let headers = String::from_utf8_lossy(&buf[..pos]);
                        content_length = parse_content_length(&headers).unwrap_or(0);
                    }
                    if let Some(hend) = header_end
                        && total >= hend + content_length
                    {
                        break;
                    }
                }
                Err(_) => break,
            }
        }

        let Some(hend) = header_end else {
            write_http_response(stream, 400, "Bad Request");
            return;
        };
        let header_str = String::from_utf8_lossy(&buf[..hend]);
        let mut lines = header_str.lines();
        let request_line = lines.next().unwrap_or("");
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("");
        let path = parts.next().unwrap_or("");

        if self.cancelled.load(Ordering::SeqCst) || Utc::now() > self.expires_at {
            write_http_response(stream, 410, "Session expired or cancelled");
            return;
        }
        let expected_path = format!("/upload/{}", self.token);
        if path != expected_path {
            write_http_response(stream, 404, "Not Found");
            return;
        }
        if method == "GET" {
            let choose = t(self.language, TextKey::PhoneChoosePdf);
            let send = t(self.language, TextKey::PhoneSendPdf);
            let page = format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>{}</title></head>\
                 <body><h1>{}</h1><form method=\"POST\" action=\"/upload/{}\">\
                 <label>{}</label><input type=\"file\" accept=\"application/pdf\" name=\"file\">\
                 <button type=\"submit\">{}</button></form></body></html>",
                self.computer_name, self.computer_name, self.token, choose, send
            );
            write_http_response(stream, 200, &page);
            return;
        }
        if method != "POST" {
            write_http_response(stream, 405, "Method Not Allowed");
            return;
        }
        if content_length > self.max_upload_bytes {
            write_http_response(stream, 413, "File exceeds upload limit");
            return;
        }
        if self.consumed.swap(true, Ordering::SeqCst) {
            write_http_response(stream, 409, "Session already used");
            return;
        }

        let body = &buf[hend..total.min(hend + content_length)];
        let display_filename =
            parse_display_filename(&header_str).unwrap_or_else(|| "phone-upload.pdf".to_string());
        let staged_path = self
            .temp_dir_path
            .join(format!("received-{}.pdf", Uuid::new_v4().simple()));
        if fs::write(&staged_path, body).is_err() {
            write_http_response(stream, 500, "Failed to stage upload");
            return;
        }
        *self.state.lock().unwrap() = PhoneSessionState::ReceivedAndStaged {
            display_filename,
            staged_path,
            size_bytes: body.len() as u64,
        };
        write_http_response(stream, 200, "PDF received by TSS PDF");
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4)
}

fn parse_content_length(headers: &str) -> Option<usize> {
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            return v.trim().parse().ok();
        }
    }
    None
}

fn parse_display_filename(headers: &str) -> Option<String> {
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("x-filename")
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn write_http_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}
