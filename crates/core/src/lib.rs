pub mod protection;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("file unavailable: {0}")]
    FileUnavailable(PathBuf),
    #[error("access denied: {0}")]
    AccessDenied(PathBuf),
    #[error("destination would overwrite an input file: {0}")]
    OverwriteInputRejected(PathBuf),
    #[error("file changed during capture: {0}")]
    FileChanged(PathBuf),
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
}

/// Supported document formats in TSS PDF v1.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentFormat {
    Pdf,
    WordDoc,
    WordDocx,
    ExcelXls,
    ExcelXlsx,
    PowerPointPpt,
    PowerPointPptx,
    Jpeg,
    Html,
}

impl DocumentFormat {
    pub fn from_extension(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "pdf" => Some(Self::Pdf),
            "doc" => Some(Self::WordDoc),
            "docx" => Some(Self::WordDocx),
            "xls" => Some(Self::ExcelXls),
            "xlsx" => Some(Self::ExcelXlsx),
            "ppt" => Some(Self::PowerPointPpt),
            "pptx" => Some(Self::PowerPointPptx),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "html" | "htm" => Some(Self::Html),
            _ => None,
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::WordDoc => "Word (.doc)",
            Self::WordDocx => "Word (.docx)",
            Self::ExcelXls => "Excel (.xls)",
            Self::ExcelXlsx => "Excel (.xlsx)",
            Self::PowerPointPpt => "PowerPoint (.ppt)",
            Self::PowerPointPptx => "PowerPoint (.pptx)",
            Self::Jpeg => "JPEG",
            Self::Html => "HTML",
        }
    }
}

/// Content-verified format inspection result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectedFormat {
    Supported(DocumentFormat),
    /// A damaged PDF candidate (e.g., contains %PDF- header near start) eligible for Repair.
    DamagedPdfCandidate,
    Unsupported(String),
}

/// Inspect file magic bytes to verify actual format independently of filename extension.
pub fn detect_format_by_content(path: &Path) -> Result<DetectedFormat, CoreError> {
    let mut file = File::open(path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => CoreError::FileUnavailable(path.to_path_buf()),
        io::ErrorKind::PermissionDenied => CoreError::AccessDenied(path.to_path_buf()),
        _ => CoreError::Io(e),
    })?;
    let mut header = vec![0u8; 4096];
    let n = file.read(&mut header)?;
    header.truncate(n);

    if n == 0 {
        return Ok(DetectedFormat::Unsupported("empty file".to_string()));
    }

    // PDF: %PDF- within the first 1024 bytes (per PDF spec).
    let search_len = n.min(1024);
    if header[..search_len].windows(5).any(|w| w == b"%PDF-") {
        return Ok(DetectedFormat::Supported(DocumentFormat::Pdf));
    }

    // JPEG: FF D8 FF
    if n >= 3 && header[0] == 0xFF && header[1] == 0xD8 && header[2] == 0xFF {
        return Ok(DetectedFormat::Supported(DocumentFormat::Jpeg));
    }

    // OLE2 Compound Document (legacy .doc, .xls, .ppt): D0 CF 11 E0 A1 B1 1A E1
    if n >= 8 && header[..8] == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1] {
        return match DocumentFormat::from_extension(path) {
            Some(DocumentFormat::WordDoc) => Ok(DetectedFormat::Supported(DocumentFormat::WordDoc)),
            Some(DocumentFormat::ExcelXls) => {
                Ok(DetectedFormat::Supported(DocumentFormat::ExcelXls))
            }
            Some(DocumentFormat::PowerPointPpt) => {
                Ok(DetectedFormat::Supported(DocumentFormat::PowerPointPpt))
            }
            _ => Ok(DetectedFormat::Unsupported(
                "unrecognized OLE2 office document".to_string(),
            )),
        };
    }

    // ZIP / OOXML (.docx, .xlsx, .pptx): PK\x03\x04
    if n >= 4 && header[..4] == [0x50, 0x4B, 0x03, 0x04] {
        return match DocumentFormat::from_extension(path) {
            Some(DocumentFormat::WordDocx) => {
                Ok(DetectedFormat::Supported(DocumentFormat::WordDocx))
            }
            Some(DocumentFormat::ExcelXlsx) => {
                Ok(DetectedFormat::Supported(DocumentFormat::ExcelXlsx))
            }
            Some(DocumentFormat::PowerPointPptx) => {
                Ok(DetectedFormat::Supported(DocumentFormat::PowerPointPptx))
            }
            _ => Ok(DetectedFormat::Unsupported(
                "ZIP archive is not a supported Office document".to_string(),
            )),
        };
    }

    // Local HTML: starts with <!doctype html, <html, <head, <body, or utf-8 BOM + tag
    let text = String::from_utf8_lossy(&header)
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    if text.starts_with("<!doctype html")
        || text.starts_with("<html")
        || text.starts_with("<head")
        || text.starts_with("<body")
    {
        return Ok(DetectedFormat::Supported(DocumentFormat::Html));
    }

    // Damaged PDF candidate: contains PDF structural markers even if header is corrupted.
    let raw_str = String::from_utf8_lossy(&header);
    if raw_str.contains("endobj") || raw_str.contains("/Type /Page") || raw_str.contains("xref") {
        return Ok(DetectedFormat::DamagedPdfCandidate);
    }

    Ok(DetectedFormat::Unsupported(
        "file content does not match any supported format".to_string(),
    ))
}

/// Cryptographic + metadata identity for a specific version of a file.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileIdentity {
    pub sha256: String,
    pub size_bytes: u64,
    pub modified_epoch_secs: i64,
}

impl FileIdentity {
    pub fn compute(path: &Path) -> Result<Self, CoreError> {
        let meta = fs::metadata(path).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => CoreError::FileUnavailable(path.to_path_buf()),
            io::ErrorKind::PermissionDenied => CoreError::AccessDenied(path.to_path_buf()),
            _ => CoreError::Io(e),
        })?;
        let modified_epoch_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        let mut file = File::open(path)?;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        let mut total = 0u64;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            total += n as u64;
        }
        let digest = hasher.finalize();
        let sha256 = digest.iter().map(|b| format!("{b:02x}")).collect();
        Ok(Self {
            sha256,
            size_bytes: total,
            modified_epoch_secs,
        })
    }
}

/// Scanner and definition configuration fingerprint for check reuse rules.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CheckConfigIdentity {
    pub engine_name: String,
    pub engine_version: String,
    pub definitions_version: String,
    pub definitions_date: Option<DateTime<Utc>>,
    pub config_hash: String,
}

/// Document check outcome stored in the catalog or returned by intake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CheckStatus {
    NotChecked,
    Queued,
    Checking,
    NoKnownThreats {
        checked_at: DateTime<Utc>,
        config: CheckConfigIdentity,
        definitions_outdated: bool,
    },
    Incomplete {
        reason: IncompleteReason,
        detail: String,
    },
    ThreatDetected {
        threat_name: String,
        checked_at: DateTime<Utc>,
        config: CheckConfigIdentity,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncompleteReason {
    Timeout,
    ScannerUnavailable,
    DefinitionsMissing,
    SizeLimit,
    ProtectedContent,
    SkippedContent,
    Cancelled,
    WorkerError,
}

/// Named user action for scoped one-time confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionKind {
    Preview,
    OpenReader,
    MergePdfs,
    SplitPdf,
    RemovePages,
    ExtractPages,
    ReorderPages,
    CompressPdf,
    RepairPdf,
    OcrPdf,
    ConvertToPdf(String),
    ConvertFromPdf(String),
    AddToLibrary,
}

impl ActionKind {
    pub fn label(&self) -> String {
        match self {
            Self::Preview => "Preview".to_string(),
            Self::OpenReader => "Open".to_string(),
            Self::MergePdfs => "Merge PDFs".to_string(),
            Self::SplitPdf => "Split PDF".to_string(),
            Self::RemovePages => "Remove pages".to_string(),
            Self::ExtractPages => "Extract pages".to_string(),
            Self::ReorderPages => "Reorder pages".to_string(),
            Self::CompressPdf => "Compress PDF".to_string(),
            Self::RepairPdf => "Repair PDF".to_string(),
            Self::OcrPdf => "OCR PDF".to_string(),
            Self::ConvertToPdf(name) => format!("Convert {name} to PDF"),
            Self::ConvertFromPdf(name) => format!("Convert PDF to {name}"),
            Self::AddToLibrary => "Add to library".to_string(),
        }
    }
}

/// Checks whether `dest` refers to the same file as any path in `inputs`,
/// including via symlinks or alternate relative/canonical paths.
pub fn ensure_not_overwriting_inputs(dest: &Path, inputs: &[PathBuf]) -> Result<(), CoreError> {
    let dest_canon = canonicalize_or_parent(dest);
    for input in inputs {
        let input_canon = canonicalize_or_parent(input);
        if dest_canon == input_canon {
            return Err(CoreError::OverwriteInputRejected(dest.to_path_buf()));
        }
    }
    Ok(())
}

fn canonicalize_or_parent(path: &Path) -> PathBuf {
    if let Ok(c) = fs::canonicalize(path) {
        return c;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(cp) = fs::canonicalize(parent)
    {
        return cp.join(name);
    }
    path.to_path_buf()
}

/// Atomically writes a prepared temporary file to `dest` without leaving partial files visible.
pub fn atomic_commit_file(
    prepared_temp: &Path,
    dest: &Path,
    inputs: &[PathBuf],
) -> Result<(), CoreError> {
    ensure_not_overwriting_inputs(dest, inputs)?;
    let parent = dest.parent().ok_or_else(|| {
        CoreError::Io(io::Error::new(io::ErrorKind::InvalidInput, "no parent dir"))
    })?;
    if !parent.exists() {
        return Err(CoreError::Io(io::Error::new(
            io::ErrorKind::NotFound,
            format!("destination directory does not exist: {}", parent.display()),
        )));
    }
    let stage_name = format!(".tss-pdf-stage-{}.tmp", Uuid::new_v4().simple());
    let stage_path = parent.join(stage_name);
    if let Err(e) = fs::copy(prepared_temp, &stage_path) {
        let _ = fs::remove_file(&stage_path);
        return Err(CoreError::Io(e));
    }
    if let Err(e) = fs::rename(&stage_path, dest) {
        let _ = fs::remove_file(&stage_path);
        return Err(CoreError::Io(e));
    }
    Ok(())
}

/// Manages private app-owned temporary workspaces keyed by job ID so abandoned
/// work (decrypted copies, OCR text, partial exports, staged phone uploads)
/// can be safely cleaned up on restart without touching completed outputs.
#[derive(Debug, Clone)]
pub struct TempJobStore {
    root: PathBuf,
}

impl TempJobStore {
    pub fn new(root: PathBuf) -> Result<Self, CoreError> {
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn create_job_dir(&self, kind: &str) -> Result<JobTempDir, CoreError> {
        let id = Uuid::new_v4();
        let dir = self.root.join(format!("job-{kind}-{}", id.simple()));
        fs::create_dir_all(&dir)?;
        Ok(JobTempDir { id, path: dir })
    }

    /// Removes all abandoned job directories under this store root. Safe to repeat.
    pub fn cleanup_abandoned_jobs(&self) -> Result<usize, CoreError> {
        if !self.root.exists() {
            return Ok(0);
        }
        let mut removed = 0usize;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("job-") {
                let path = entry.path();
                if path.is_dir() {
                    if fs::remove_dir_all(&path).is_ok() {
                        removed += 1;
                    }
                } else if fs::remove_file(&path).is_ok() {
                    removed += 1;
                }
            }
        }
        Ok(removed)
    }
}

#[derive(Debug, Clone)]
pub struct JobTempDir {
    pub id: Uuid,
    pub path: PathBuf,
}

impl JobTempDir {
    pub fn file_path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    pub fn cleanup(&self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
