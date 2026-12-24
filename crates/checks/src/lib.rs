pub mod definitions;

use chrono::{DateTime, Duration, Utc};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;
use tss_catalog::Catalog;
use tss_core::{
    ActionKind, CheckConfigIdentity, CheckStatus, CoreError, DetectedFormat, DocumentFormat,
    FileIdentity, IncompleteReason, TempJobStore, detect_format_by_content,
};

#[derive(Debug, Error)]
pub enum CheckError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("catalog error: {0}")]
    Catalog(#[from] tss_catalog::CatalogError),
}

#[derive(Debug, Clone)]
pub enum ScanVerdict {
    Clean {
        definitions_outdated: bool,
    },
    Threat {
        threat_name: String,
    },
    Incomplete {
        reason: IncompleteReason,
        detail: String,
    },
}

pub trait MalwareScanner: Send + Sync {
    fn config_identity(&self) -> CheckConfigIdentity;
    fn scan_file(&self, path: &Path) -> ScanVerdict;
}

/// Real local ClamAV CLI adapter (`clamscan`) using a local definition directory.
/// Runs completely offline with no network access.
#[derive(Debug, Clone)]
pub struct ClamScanAdapter {
    pub binary_path: PathBuf,
    pub database_dir: PathBuf,
    pub max_file_size_mb: u64,
}

impl ClamScanAdapter {
    pub fn system_default() -> Self {
        Self {
            binary_path: PathBuf::from("clamscan"),
            database_dir: PathBuf::from("/var/lib/clamav"),
            max_file_size_mb: 256,
        }
    }

    pub fn with_database_dir(database_dir: PathBuf) -> Self {
        Self {
            binary_path: PathBuf::from("clamscan"),
            database_dir,
            max_file_size_mb: 256,
        }
    }

    fn detect_definitions_info(&self) -> (String, Option<DateTime<Utc>>, bool) {
        let mut newest: Option<DateTime<Utc>> = None;
        let mut count = 0usize;
        if let Ok(entries) = fs::read_dir(&self.database_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if let Some(ext) = p.extension().and_then(|e| e.to_str())
                    && matches!(ext, "cvd" | "cld" | "cud")
                {
                    count += 1;
                    if let Ok(meta) = entry.metadata()
                        && let Ok(modified) = meta.modified()
                    {
                        let dt: DateTime<Utc> = modified.into();
                        if newest.is_none_or(|cur| dt > cur) {
                            newest = Some(dt);
                        }
                    }
                }
            }
        }
        let outdated = newest.is_some_and(|dt| Utc::now() - dt > Duration::days(30));
        let version = match newest {
            Some(dt) => format!("local-{count}-files-{}", dt.format("%Y%m%d")),
            None => "missing".to_string(),
        };
        (version, newest, outdated)
    }

    pub fn has_usable_definitions(&self) -> bool {
        let (ver, _, _) = self.detect_definitions_info();
        ver != "missing"
    }
}

impl MalwareScanner for ClamScanAdapter {
    fn config_identity(&self) -> CheckConfigIdentity {
        let engine_version = Command::new(&self.binary_path)
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| "unavailable".to_string());
        let (definitions_version, definitions_date, _) = self.detect_definitions_info();
        CheckConfigIdentity {
            engine_name: "clamscan".to_string(),
            engine_version,
            definitions_version,
            definitions_date,
            config_hash: format!("max-mb={}", self.max_file_size_mb),
        }
    }

    fn scan_file(&self, path: &Path) -> ScanVerdict {
        if !self.has_usable_definitions() {
            return ScanVerdict::Incomplete {
                reason: IncompleteReason::DefinitionsMissing,
                detail: format!(
                    "No ClamAV definitions found in {}",
                    self.database_dir.display()
                ),
            };
        }
        let (_, _, outdated) = self.detect_definitions_info();

        // Fast path: when using the system ClamAV database, try `clamdscan --fdpass` first.
        // If a local clamd daemon is running, scans complete in <50ms instead of ~6s.
        // Any daemon/socket error (exit code 2 or missing binary) seamlessly falls back to `clamscan`.
        if self.database_dir == Path::new("/var/lib/clamav")
            && let Ok(out) = Command::new("clamdscan")
                .arg("--no-summary")
                .arg("--infected")
                .arg("--fdpass")
                .arg(path)
                .output()
        {
            match out.status.code() {
                Some(0) => {
                    return ScanVerdict::Clean {
                        definitions_outdated: outdated,
                    };
                }
                Some(1) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let threat = stdout
                        .lines()
                        .find_map(|line| {
                            line.rsplit_once(": ")
                                .map(|(_, rest)| rest.trim_end_matches(" FOUND").trim().to_string())
                        })
                        .unwrap_or_else(|| "Malware.Detected".to_string());
                    return ScanVerdict::Threat {
                        threat_name: threat,
                    };
                }
                _ => {} // Daemon unavailable; fall through to standalone `clamscan`.
            }
        }

        let output = Command::new(&self.binary_path)
            .arg("--no-summary")
            .arg("--infected")
            .arg(format!("--max-filesize={}M", self.max_file_size_mb))
            .arg(format!("--max-scansize={}M", self.max_file_size_mb * 2))
            .arg("--database")
            .arg(&self.database_dir)
            .arg(path)
            .output();

        match output {
            Err(e) => ScanVerdict::Incomplete {
                reason: IncompleteReason::ScannerUnavailable,
                detail: format!("failed to invoke clamscan: {e}"),
            },
            Ok(out) => match out.status.code() {
                Some(0) => ScanVerdict::Clean {
                    definitions_outdated: outdated,
                },
                Some(1) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let threat = stdout
                        .lines()
                        .find_map(|line| {
                            line.rsplit_once(": ")
                                .map(|(_, rest)| rest.trim_end_matches(" FOUND").trim().to_string())
                        })
                        .unwrap_or_else(|| "Malware.Detected".to_string());
                    ScanVerdict::Threat {
                        threat_name: threat,
                    }
                }
                _ => {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    ScanVerdict::Incomplete {
                        reason: IncompleteReason::WorkerError,
                        detail: if stderr.is_empty() {
                            format!("clamscan exited with {:?}", out.status.code())
                        } else {
                            stderr
                        },
                    }
                }
            },
        }
    }
}

/// A captured, immutable snapshot of an input file that both the scanner and worker read.
#[derive(Debug, Clone)]
pub struct StableInput {
    pub original_path: PathBuf,
    pub snapshot_path: PathBuf,
    pub identity: FileIdentity,
    pub format: DocumentFormat,
}

/// Result of gating access to a document for a specific action.
#[derive(Debug, Clone)]
pub enum OpeningDecision {
    Permitted {
        input: StableInput,
        status: CheckStatus,
        reused_previous_check: bool,
        opened_without_completed_check: bool,
    },
    NeedsConfirmation {
        input: StableInput,
        action: ActionKind,
        reason: IncompleteReason,
        detail: String,
    },
    BlockedThreat {
        original_path: PathBuf,
        threat_name: String,
    },
    RejectedUnsupported {
        original_path: PathBuf,
        reason: String,
    },
}

/// One-time confirmation token scoped to a specific file version and named action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneTimeConfirmation {
    pub file_sha256: String,
    pub action: ActionKind,
}

pub struct DocumentChecker<S: MalwareScanner> {
    scanner: S,
    temp_store: TempJobStore,
}

impl<S: MalwareScanner> DocumentChecker<S> {
    pub fn new(scanner: S, temp_store: TempJobStore) -> Self {
        Self {
            scanner,
            temp_store,
        }
    }

    pub fn scanner(&self) -> &S {
        &self.scanner
    }

    /// Captures a stable copy of `path`, verifies content format, checks reusable catalog summary,
    /// or runs the local scanner. Enforces all Document Checks rules.
    pub fn check_for_action(
        &self,
        catalog: Option<&mut Catalog>,
        path: &Path,
        action: ActionKind,
        confirmation: Option<&OneTimeConfirmation>,
    ) -> Result<OpeningDecision, CheckError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let id_before = FileIdentity::compute(&canonical)?;

        // Capture a private stable snapshot so scanner and worker read identical bytes.
        let job_dir = self.temp_store.create_job_dir("intake")?;
        let file_name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "input.bin".to_string());
        let snapshot_path = job_dir.file_path(&file_name);
        fs::copy(&canonical, &snapshot_path)?;

        let id_snap = FileIdentity::compute(&snapshot_path)?;
        if id_snap.sha256 != id_before.sha256 {
            job_dir.cleanup();
            return Err(CheckError::Core(CoreError::FileChanged(canonical)));
        }

        // Verify actual format by content.
        let detected = detect_format_by_content(&snapshot_path)?;
        let format = match detected {
            DetectedFormat::Supported(fmt) => fmt,
            DetectedFormat::DamagedPdfCandidate if action == ActionKind::RepairPdf => {
                DocumentFormat::Pdf
            }
            DetectedFormat::DamagedPdfCandidate => {
                job_dir.cleanup();
                return Ok(OpeningDecision::RejectedUnsupported {
                    original_path: canonical,
                    reason: "damaged PDF cannot be opened normally; try Repair PDF".to_string(),
                });
            }
            DetectedFormat::Unsupported(reason) => {
                job_dir.cleanup();
                return Ok(OpeningDecision::RejectedUnsupported {
                    original_path: canonical,
                    reason,
                });
            }
        };

        let stable = StableInput {
            original_path: canonical.clone(),
            snapshot_path: snapshot_path.clone(),
            identity: id_snap.clone(),
            format,
        };

        let current_cfg = self.scanner.config_identity();

        // Check if catalog has a reusable completed check for these exact bytes + scanner config.
        if let Some(cat) = catalog.as_deref()
            && let Some(record) = cat.get_document_by_path(&canonical)?
            && record.last_checked_sha256.as_deref() == Some(&id_snap.sha256)
        {
            match &record.check_status {
                CheckStatus::NoKnownThreats { config, .. } if config == &current_cfg => {
                    return Ok(OpeningDecision::Permitted {
                        input: stable,
                        status: record.check_status,
                        reused_previous_check: true,
                        opened_without_completed_check: false,
                    });
                }
                CheckStatus::ThreatDetected {
                    threat_name,
                    config,
                    ..
                } if config == &current_cfg => {
                    job_dir.cleanup();
                    return Ok(OpeningDecision::BlockedThreat {
                        original_path: canonical,
                        threat_name: threat_name.clone(),
                    });
                }
                _ => {}
            }
        }

        // Run local scanner on the stable snapshot.
        match self.scanner.scan_file(&snapshot_path) {
            ScanVerdict::Clean {
                definitions_outdated,
            } => {
                let status = CheckStatus::NoKnownThreats {
                    checked_at: Utc::now(),
                    config: current_cfg,
                    definitions_outdated,
                };
                if let Some(cat) = catalog {
                    cat.update_check_status(&canonical, &id_snap.sha256, &status)?;
                }
                Ok(OpeningDecision::Permitted {
                    input: stable,
                    status,
                    reused_previous_check: false,
                    opened_without_completed_check: false,
                })
            }
            ScanVerdict::Threat { threat_name } => {
                let status = CheckStatus::ThreatDetected {
                    threat_name: threat_name.clone(),
                    checked_at: Utc::now(),
                    config: current_cfg,
                };
                if let Some(cat) = catalog {
                    cat.update_check_status(&canonical, &id_snap.sha256, &status)?;
                }
                job_dir.cleanup();
                Ok(OpeningDecision::BlockedThreat {
                    original_path: canonical,
                    threat_name,
                })
            }
            ScanVerdict::Incomplete { reason, detail } => {
                let status = CheckStatus::Incomplete {
                    reason,
                    detail: detail.clone(),
                };
                if let Some(cat) = catalog {
                    cat.update_check_status(&canonical, &id_snap.sha256, &status)?;
                }
                // Check if the user provided a matching one-time confirmation for this exact version and action.
                let confirmed = confirmation
                    .is_some_and(|c| c.file_sha256 == id_snap.sha256 && c.action == action);
                if confirmed && action != ActionKind::AddToLibrary {
                    Ok(OpeningDecision::Permitted {
                        input: stable,
                        status,
                        reused_previous_check: false,
                        opened_without_completed_check: true,
                    })
                } else {
                    Ok(OpeningDecision::NeedsConfirmation {
                        input: stable,
                        action,
                        reason,
                        detail,
                    })
                }
            }
        }
    }
}
