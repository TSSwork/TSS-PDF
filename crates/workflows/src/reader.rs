use crate::WorkflowError;
use std::path::{Path, PathBuf};
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision};
use tss_core::{ActionKind, DocumentFormat, JobTempDir, TempJobStore};
use tss_engines::PdfEngine;
use tss_engines::office::OfficeToPdfEngine;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindResult {
    Matches(Vec<TextMatch>),
    NoMatches,
    /// Document has no searchable text on any page -> Reader should offer OCR.
    ImageOnlySuggestOcr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextMatch {
    pub page: usize,
    pub byte_offset: usize,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintScope {
    CurrentPage,
    PageRange { start: usize, end: usize },
    AllPages,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJobPlan {
    pub pages: Vec<usize>,
    pub source_name: String,
}

#[derive(Debug)]
pub struct ReaderSession {
    pub original_path: PathBuf,
    pub format: DocumentFormat,
    pub readable_path: PathBuf,
    pub temp_preview_dir: Option<JobTempDir>,
    pub page_count: usize,
    pub page_texts: Vec<String>,
    pub current_page: usize,
    pub zoom_percent: u16,
    pub opened_without_completed_check: bool,
}

impl ReaderSession {
    /// Opens a PDF, JPEG, Office, or local HTML file through Document Checks.
    /// Office documents are converted into a temporary local read-only PDF preview.
    #[allow(clippy::too_many_arguments)]
    pub fn open<S: MalwareScanner, E: PdfEngine>(
        catalog: Option<&mut Catalog>,
        checker: &DocumentChecker<S>,
        pdf_engine: &E,
        office_engine: Option<&dyn OfficeToPdfEngine>,
        temp_store: &TempJobStore,
        path: &Path,
        is_quick_preview: bool,
        confirmation: Option<&OneTimeConfirmation>,
    ) -> Result<Self, WorkflowError> {
        let action = if is_quick_preview {
            ActionKind::Preview
        } else {
            ActionKind::OpenReader
        };
        let decision = checker.check_for_action(catalog, path, action, confirmation)?;

        let (input, opened_without_completed_check) = match decision {
            OpeningDecision::Permitted {
                input,
                opened_without_completed_check,
                ..
            } => (input, opened_without_completed_check),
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

        match input.format {
            DocumentFormat::Pdf => {
                let info = pdf_engine.validate_pdf(&input.snapshot_path)?;
                Ok(Self {
                    original_path: input.original_path,
                    format: DocumentFormat::Pdf,
                    readable_path: input.snapshot_path,
                    temp_preview_dir: None,
                    page_count: info.page_count,
                    page_texts: info.page_texts,
                    current_page: 1,
                    zoom_percent: 100,
                    opened_without_completed_check,
                })
            }
            DocumentFormat::Jpeg => Ok(Self {
                original_path: input.original_path,
                format: DocumentFormat::Jpeg,
                readable_path: input.snapshot_path,
                temp_preview_dir: None,
                page_count: 1,
                page_texts: vec![String::new()],
                current_page: 1,
                zoom_percent: 100,
                opened_without_completed_check,
            }),
            DocumentFormat::WordDoc
            | DocumentFormat::WordDocx
            | DocumentFormat::ExcelXls
            | DocumentFormat::ExcelXlsx
            | DocumentFormat::PowerPointPpt
            | DocumentFormat::PowerPointPptx => {
                let office = office_engine.ok_or_else(|| {
                    WorkflowError::Engine(tss_engines::EngineError::Unavailable(
                        "office preview engine unavailable".to_string(),
                    ))
                })?;
                let preview_dir = temp_store.create_job_dir("reader-preview")?;
                let preview_pdf = preview_dir.file_path("preview.pdf");
                office.convert_to_pdf(&input.snapshot_path, &preview_pdf, false)?;
                let info = pdf_engine.validate_pdf(&preview_pdf)?;
                Ok(Self {
                    original_path: input.original_path,
                    format: input.format,
                    readable_path: preview_pdf,
                    temp_preview_dir: Some(preview_dir),
                    page_count: info.page_count,
                    page_texts: info.page_texts,
                    current_page: 1,
                    zoom_percent: 100,
                    opened_without_completed_check,
                })
            }
            DocumentFormat::Html => Ok(Self {
                original_path: input.original_path,
                format: DocumentFormat::Html,
                readable_path: input.snapshot_path,
                temp_preview_dir: None,
                page_count: 1,
                page_texts: vec![String::new()],
                current_page: 1,
                zoom_percent: 100,
                opened_without_completed_check,
            }),
        }
    }

    pub fn has_searchable_text(&self) -> bool {
        self.page_texts.iter().any(|t| !t.trim().is_empty())
    }

    pub fn go_to_page(&mut self, page: usize) {
        if page >= 1 && page <= self.page_count {
            self.current_page = page;
        }
    }

    pub fn set_zoom(&mut self, percent: u16) {
        self.zoom_percent = percent.clamp(25, 400);
    }

    pub fn find(&self, query: &str) -> FindResult {
        if !self.has_searchable_text() {
            return FindResult::ImageOnlySuggestOcr;
        }
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return FindResult::NoMatches;
        }
        let mut matches = Vec::new();
        for (idx, text) in self.page_texts.iter().enumerate() {
            let lower = text.to_lowercase();
            let mut start = 0;
            while let Some(pos) = lower[start..].find(&q) {
                let abs = start + pos;
                matches.push(TextMatch {
                    page: idx + 1,
                    byte_offset: abs,
                    snippet: text.trim().to_string(),
                });
                start = abs + q.len();
            }
        }
        if matches.is_empty() {
            FindResult::NoMatches
        } else {
            FindResult::Matches(matches)
        }
    }

    pub fn copy_page_text(&self, page: usize) -> Option<&str> {
        self.page_texts
            .get(page.checked_sub(1)?)
            .map(String::as_str)
    }

    pub fn plan_print(&self, scope: PrintScope) -> Result<PrintJobPlan, WorkflowError> {
        let pages = match scope {
            PrintScope::CurrentPage => vec![self.current_page],
            PrintScope::AllPages => (1..=self.page_count).collect(),
            PrintScope::PageRange { start, end } => {
                if start == 0 || end < start || end > self.page_count {
                    return Err(WorkflowError::InvalidPageRange {
                        start,
                        end,
                        page_count: self.page_count,
                    });
                }
                (start..=end).collect()
            }
        };
        let source_name = self
            .original_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "document".to_string());
        Ok(PrintJobPlan { pages, source_name })
    }

    /// Closes the reader and cleans up any temporary read-only preview directory.
    pub fn close(self) {
        if let Some(dir) = self.temp_preview_dir {
            dir.cleanup();
        }
    }
}
