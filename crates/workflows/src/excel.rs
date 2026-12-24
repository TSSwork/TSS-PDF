use crate::WorkflowError;
use std::path::{Path, PathBuf};
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision};
use tss_core::{ActionKind, DocumentFormat, JobTempDir, TempJobStore, atomic_commit_file};
use tss_engines::PdfEngine;
use tss_engines::office::{ExcelToPdfOptions, OfficeToPdfEngine};

#[derive(Debug)]
pub struct PreparedExcelPdf {
    pub temp_dir: JobTempDir,
    pub prepared_pdf: PathBuf,
    pub source_path: PathBuf,
    pub page_count: usize,
    pub page_texts: Vec<String>,
    pub warnings: Vec<String>,
}

impl PreparedExcelPdf {
    pub fn save_as(&self, dest: &Path) -> Result<(), WorkflowError> {
        atomic_commit_file(
            &self.prepared_pdf,
            dest,
            std::slice::from_ref(&self.source_path),
        )?;
        Ok(())
    }

    pub fn discard(self) {
        self.temp_dir.cleanup();
    }
}

pub struct ExcelToPdfSession {
    pub source_path: PathBuf,
    pub snapshot_path: PathBuf,
    pub options: ExcelToPdfOptions,
}

impl ExcelToPdfSession {
    pub fn open<S: MalwareScanner>(
        catalog: Option<&mut Catalog>,
        checker: &DocumentChecker<S>,
        path: &Path,
        options: ExcelToPdfOptions,
        confirmation: Option<&OneTimeConfirmation>,
    ) -> Result<Self, WorkflowError> {
        let decision = checker.check_for_action(
            catalog,
            path,
            ActionKind::ConvertToPdf("Excel".to_string()),
            confirmation,
        )?;
        let input = match decision {
            OpeningDecision::Permitted { input, .. } => input,
            OpeningDecision::BlockedThreat {
                original_path,
                threat_name,
            } => {
                return Err(WorkflowError::ThreatBlocked {
                    path: original_path,
                    threat_name,
                });
            }
            OpeningDecision::NeedsConfirmation { input, action, .. } => {
                return Err(WorkflowError::ConfirmationRequired {
                    path: input.original_path,
                    sha256: input.identity.sha256,
                    action: action.label(),
                });
            }
            OpeningDecision::RejectedUnsupported {
                original_path,
                reason,
            } => {
                return Err(WorkflowError::UnsupportedInput {
                    path: original_path,
                    reason,
                });
            }
        };

        if !matches!(
            input.format,
            DocumentFormat::ExcelXls | DocumentFormat::ExcelXlsx
        ) {
            return Err(WorkflowError::UnsupportedInput {
                path: input.original_path,
                reason: format!(
                    "expected Excel (.xls/.xlsx), got {}",
                    input.format.display_name()
                ),
            });
        }

        Ok(Self {
            source_path: input.original_path,
            snapshot_path: input.snapshot_path,
            options,
        })
    }

    pub fn prepare_preview<O: OfficeToPdfEngine, E: PdfEngine>(
        &self,
        office_engine: &O,
        pdf_engine: &E,
        temp_store: &TempJobStore,
    ) -> Result<PreparedExcelPdf, WorkflowError> {
        let temp_dir = temp_store.create_job_dir("excel-to-pdf")?;
        let prepared_pdf = temp_dir.file_path("register.pdf");
        let res = office_engine.convert_to_pdf(
            &self.snapshot_path,
            &prepared_pdf,
            self.options.fit_to_page_width,
        )?;
        let info = pdf_engine.validate_pdf(&prepared_pdf)?;
        Ok(PreparedExcelPdf {
            temp_dir,
            prepared_pdf,
            source_path: self.source_path.clone(),
            page_count: info.page_count,
            page_texts: info.page_texts,
            warnings: res.warnings,
        })
    }
}
