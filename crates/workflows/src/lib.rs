pub mod convert;
pub mod excel;
pub mod ocr;
pub mod optimize;
pub mod organize;
pub mod phone;
pub mod reader;

use std::path::{Path, PathBuf};
use thiserror::Error;
use tss_catalog::Catalog;
use tss_checks::{
    CheckError, DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision,
};
use tss_core::{ActionKind, CoreError, JobTempDir, TempJobStore, atomic_commit_file};
use tss_engines::{EngineError, PdfEngine};

#[derive(Debug, Error)]
pub enum WorkflowError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),
    #[error("check error: {0}")]
    Check(#[from] CheckError),
    #[error("engine error: {0}")]
    Engine(#[from] EngineError),
    #[error("merge requires at least two PDFs")]
    NotEnoughInputs,
    #[error("input blocked by threat detection: {path} ({threat_name})")]
    ThreatBlocked { path: PathBuf, threat_name: String },
    #[error("input requires one-time confirmation for {action}: {path}")]
    ConfirmationRequired {
        path: PathBuf,
        sha256: String,
        action: String,
    },
    #[error("unsupported input: {path}: {reason}")]
    UnsupportedInput { path: PathBuf, reason: String },
    #[error("no prepared output available to save")]
    NoPreparedOutput,
    #[error("invalid page range {start}..={end} for {page_count}-page document")]
    InvalidPageRange {
        start: usize,
        end: usize,
        page_count: usize,
    },
    #[error("missing OCR language packs: {0:?}")]
    MissingOcrPacks(Vec<String>),
    #[error("no new OCR text recognized; cannot create a new searchable PDF")]
    NoNewOcrText,
    #[error(
        "some selected pages did not complete OCR; explicit partial save confirmation required"
    )]
    PartialOcrConfirmationRequired,
    #[error("invalid operation: {0}")]
    InvalidOperation(String),
    #[error(
        "digital signature detected in {signed_paths:?}; confirmation required before {action}"
    )]
    SignedInputConfirmationRequired {
        signed_paths: Vec<PathBuf>,
        action: String,
    },
    #[error("protected copy confirmation required: {0}")]
    ProtectedCopyConfirmationRequired(String),
}

#[derive(Debug)]
pub struct PreparedMerge {
    pub temp_dir: JobTempDir,
    pub prepared_pdf: PathBuf,
    pub source_paths: Vec<PathBuf>,
    pub page_count: usize,
    pub saved_destinations: Vec<PathBuf>,
}

impl PreparedMerge {
    pub fn save_as(&mut self, dest: &Path) -> Result<(), WorkflowError> {
        atomic_commit_file(&self.prepared_pdf, dest, &self.source_paths)?;
        self.saved_destinations.push(dest.to_path_buf());
        Ok(())
    }

    pub fn cancel_save_as(&self) {
        // Leave prepared_pdf intact so the user can retry Save As later in this session.
    }

    pub fn discard(self) {
        self.temp_dir.cleanup();
    }
}

pub struct MergeSession {
    pub ordered_sources: Vec<PathBuf>,
    pub decisions: Vec<OpeningDecision>,
}

impl MergeSession {
    pub fn new(sources: Vec<PathBuf>) -> Self {
        Self {
            ordered_sources: sources,
            decisions: Vec::new(),
        }
    }

    pub fn move_earlier(&mut self, index: usize) {
        if index > 0 && index < self.ordered_sources.len() {
            self.ordered_sources.swap(index, index - 1);
        }
    }

    pub fn move_later(&mut self, index: usize) {
        if index + 1 < self.ordered_sources.len() {
            self.ordered_sources.swap(index, index + 1);
        }
    }

    pub fn remove_source(&mut self, index: usize) {
        if index < self.ordered_sources.len() {
            self.ordered_sources.remove(index);
        }
    }

    pub fn check_and_prepare<S: MalwareScanner, E: PdfEngine>(
        &mut self,
        mut catalog: Option<&mut Catalog>,
        checker: &DocumentChecker<S>,
        engine: &E,
        temp_store: &TempJobStore,
        confirmations: &[OneTimeConfirmation],
    ) -> Result<PreparedMerge, WorkflowError> {
        if self.ordered_sources.len() < 2 {
            return Err(WorkflowError::NotEnoughInputs);
        }

        self.decisions.clear();
        let mut permitted_snapshots = Vec::with_capacity(self.ordered_sources.len());

        for src in &self.ordered_sources {
            // Find any confirmation matching this file's current hash or just pass any MergePdfs confirmation.
            let matching_conf = confirmations
                .iter()
                .find(|c| c.action == ActionKind::MergePdfs);
            let decision = checker.check_for_action(
                catalog.as_deref_mut(),
                src,
                ActionKind::MergePdfs,
                matching_conf,
            )?;

            match &decision {
                OpeningDecision::Permitted { input, .. } => {
                    permitted_snapshots.push(input.snapshot_path.clone());
                }
                OpeningDecision::BlockedThreat {
                    original_path,
                    threat_name,
                } => {
                    self.decisions.push(decision.clone());
                    return Err(WorkflowError::ThreatBlocked {
                        path: original_path.clone(),
                        threat_name: threat_name.clone(),
                    });
                }
                OpeningDecision::NeedsConfirmation { input, action, .. } => {
                    let path = input.original_path.clone();
                    let sha256 = input.identity.sha256.clone();
                    let action_label = action.label();
                    self.decisions.push(decision);
                    return Err(WorkflowError::ConfirmationRequired {
                        path,
                        sha256,
                        action: action_label,
                    });
                }
                OpeningDecision::RejectedUnsupported {
                    original_path,
                    reason,
                } => {
                    let p = original_path.clone();
                    let r = reason.clone();
                    self.decisions.push(decision);
                    return Err(WorkflowError::UnsupportedInput { path: p, reason: r });
                }
            }
            self.decisions.push(decision);
        }

        let job_dir = temp_store.create_job_dir("merge")?;
        let prepared_pdf = job_dir.file_path("merged.pdf");
        if let Err(e) = engine.merge_pdfs(&permitted_snapshots, &prepared_pdf) {
            job_dir.cleanup();
            return Err(WorkflowError::Engine(e));
        }

        let validation = match engine.validate_pdf(&prepared_pdf) {
            Ok(info) => info,
            Err(e) => {
                job_dir.cleanup();
                return Err(WorkflowError::Engine(e));
            }
        };

        Ok(PreparedMerge {
            temp_dir: job_dir,
            prepared_pdf,
            source_paths: self.ordered_sources.clone(),
            page_count: validation.page_count,
            saved_destinations: Vec::new(),
        })
    }
}
