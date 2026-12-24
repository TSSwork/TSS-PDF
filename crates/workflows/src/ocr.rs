use crate::WorkflowError;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use tss_catalog::Catalog;
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation, OpeningDecision};
use tss_core::{ActionKind, JobTempDir, TempJobStore, atomic_commit_file};
use tss_engines::PdfEngine;
use tss_engines::ocr::{OcrEngine, OcrLanguagePackManager, write_searchable_pdf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageOcrState {
    NotProcessed,
    OutsideSelectedRange,
    ExistingText(String),
    Recognized {
        text: String,
        languages: Vec<String>,
    },
    NoTextFound,
    RecognitionFailed(String),
}

#[derive(Debug)]
pub struct PreparedSearchablePdf {
    pub temp_dir: JobTempDir,
    pub prepared_pdf: PathBuf,
    pub source_path: PathBuf,
    pub pages_with_new_text: Vec<usize>,
    pub is_partial: bool,
}

impl PreparedSearchablePdf {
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

pub struct OcrSession {
    pub source_path: PathBuf,
    pub snapshot_path: PathBuf,
    pub page_count: usize,
    pub selected_pages: HashSet<usize>,
    pub languages: Vec<String>,
    pub page_states: BTreeMap<usize, PageOcrState>,
    pub already_searchable: bool,
}

impl OcrSession {
    pub fn open<S: MalwareScanner, E: PdfEngine>(
        catalog: Option<&mut Catalog>,
        checker: &DocumentChecker<S>,
        pdf_engine: &E,
        path: &Path,
        languages: Vec<String>,
        selected_pages: Option<Vec<usize>>,
        confirmation: Option<&OneTimeConfirmation>,
    ) -> Result<Self, WorkflowError> {
        let decision = checker.check_for_action(catalog, path, ActionKind::OcrPdf, confirmation)?;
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

        let info = pdf_engine.validate_pdf(&input.snapshot_path)?;
        let selected: HashSet<usize> = match selected_pages {
            Some(pages) => pages
                .into_iter()
                .filter(|&p| p >= 1 && p <= info.page_count)
                .collect(),
            None => (1..=info.page_count).collect(),
        };

        let mut page_states = BTreeMap::new();
        let mut all_have_text = info.page_count > 0;
        for page in 1..=info.page_count {
            let existing = info
                .page_texts
                .get(page - 1)
                .map(|s| s.trim())
                .unwrap_or("");
            if !existing.is_empty() {
                page_states.insert(page, PageOcrState::ExistingText(existing.to_string()));
            } else {
                all_have_text = false;
                if selected.contains(&page) {
                    page_states.insert(page, PageOcrState::NotProcessed);
                } else {
                    page_states.insert(page, PageOcrState::OutsideSelectedRange);
                }
            }
        }

        Ok(Self {
            source_path: input.original_path,
            snapshot_path: input.snapshot_path,
            page_count: info.page_count,
            selected_pages: selected,
            languages,
            page_states,
            already_searchable: all_have_text,
        })
    }

    /// Runs OCR across remaining unprocessed selected pages.
    /// `cancel_after_n_pages`: optional bounded cancellation hook (e.g., user clicked Cancel OCR).
    pub fn run_ocr<O: OcrEngine>(
        &mut self,
        ocr_engine: &O,
        pack_manager: &OcrLanguagePackManager,
        cancel_after_n_pages: Option<usize>,
    ) -> Result<usize, WorkflowError> {
        let missing = pack_manager.missing_packs(&self.languages);
        if !missing.is_empty() {
            return Err(WorkflowError::MissingOcrPacks(missing));
        }

        let mut processed = 0usize;
        for page in 1..=self.page_count {
            if let Some(limit) = cancel_after_n_pages
                && processed >= limit
            {
                break;
            }
            if !matches!(
                self.page_states.get(&page),
                Some(PageOcrState::NotProcessed)
            ) {
                continue;
            }
            match ocr_engine.recognize_page(
                &self.snapshot_path,
                page,
                &self.languages,
                pack_manager.tessdata_dir(),
            ) {
                Ok(res) => {
                    if res.text.trim().is_empty() {
                        self.page_states.insert(page, PageOcrState::NoTextFound);
                    } else {
                        self.page_states.insert(
                            page,
                            PageOcrState::Recognized {
                                text: res.text,
                                languages: res.languages_used,
                            },
                        );
                    }
                }
                Err(e) => {
                    self.page_states
                        .insert(page, PageOcrState::RecognitionFailed(e.to_string()));
                }
            }
            processed += 1;
        }
        Ok(processed)
    }

    pub fn retry_failed_pages<O: OcrEngine>(
        &mut self,
        ocr_engine: &O,
        pack_manager: &OcrLanguagePackManager,
    ) -> Result<usize, WorkflowError> {
        for state in self.page_states.values_mut() {
            if matches!(state, PageOcrState::RecognitionFailed(_)) {
                *state = PageOcrState::NotProcessed;
            }
        }
        self.run_ocr(ocr_engine, pack_manager, None)
    }

    /// Prepares a searchable PDF with an invisible text layer on recognized pages.
    /// Requires `allow_partial = true` if any selected page failed, was cancelled, or had no text.
    /// Disables saving when zero new text was recognized.
    pub fn prepare_searchable_pdf<E: PdfEngine>(
        &self,
        pdf_engine: &E,
        temp_store: &TempJobStore,
        allow_partial: bool,
    ) -> Result<PreparedSearchablePdf, WorkflowError> {
        let mut new_text_map = BTreeMap::new();
        let mut has_incomplete_selected = false;

        for (&page, state) in &self.page_states {
            match state {
                PageOcrState::Recognized { text, .. } => {
                    new_text_map.insert(page, text.clone());
                }
                PageOcrState::NotProcessed
                | PageOcrState::NoTextFound
                | PageOcrState::RecognitionFailed(_)
                    if self.selected_pages.contains(&page) =>
                {
                    has_incomplete_selected = true;
                }
                _ => {}
            }
        }

        if new_text_map.is_empty() {
            return Err(WorkflowError::NoNewOcrText);
        }
        if has_incomplete_selected && !allow_partial {
            return Err(WorkflowError::PartialOcrConfirmationRequired);
        }

        let temp_dir = temp_store.create_job_dir("ocr")?;
        let prepared_pdf = temp_dir.file_path("searchable.pdf");
        write_searchable_pdf(&self.snapshot_path, &new_text_map, &prepared_pdf)?;
        pdf_engine.validate_pdf(&prepared_pdf)?;

        Ok(PreparedSearchablePdf {
            temp_dir,
            prepared_pdf,
            source_path: self.source_path.clone(),
            pages_with_new_text: new_text_map.keys().copied().collect(),
            is_partial: has_incomplete_selected,
        })
    }
}
