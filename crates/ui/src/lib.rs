use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tss_catalog::{Catalog, DiscoveryOptions, DocumentRecord};
use tss_checks::{DocumentChecker, MalwareScanner, OneTimeConfirmation};
use tss_core::TempJobStore;
use tss_engines::PdfEngine;
use tss_workflows::{MergeSession, PreparedMerge, WorkflowError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppScreen {
    Library,
    MergeWorkspace,
}

#[derive(Debug, Clone, Default)]
pub struct LibraryContext {
    pub search_query: String,
    pub active_row: Option<PathBuf>,
    pub checked_files: Vec<PathBuf>,
    pub scroll_offset: usize,
}

pub struct AppController {
    pub screen: AppScreen,
    pub library: LibraryContext,
    pub merge_session: Option<MergeSession>,
    pub prepared_merge: Option<PreparedMerge>,
    pub documents: Vec<DocumentRecord>,
    pub discovery_options: DiscoveryOptions,
}

impl AppController {
    pub fn new() -> Self {
        Self {
            screen: AppScreen::Library,
            library: LibraryContext::default(),
            merge_session: None,
            prepared_merge: None,
            documents: Vec::new(),
            discovery_options: DiscoveryOptions::default(),
        }
    }

    pub fn add_location(&mut self, catalog: &mut Catalog, folder: &Path) -> Result<(), String> {
        catalog
            .add_location(folder, &self.discovery_options)
            .map_err(|e| e.to_string())?;
        self.documents = catalog.list_documents().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn refresh_location(&mut self, catalog: &mut Catalog, folder: &Path) -> Result<(), String> {
        catalog
            .refresh_location(folder, &self.discovery_options)
            .map_err(|e| e.to_string())?;
        self.documents = catalog.list_documents().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn toggle_check(&mut self, path: &Path) {
        if let Some(pos) = self.library.checked_files.iter().position(|p| p == path) {
            self.library.checked_files.remove(pos);
        } else {
            self.library.checked_files.push(path.to_path_buf());
        }
    }

    pub fn open_merge_from_checked(&mut self) -> Result<(), String> {
        if self.library.checked_files.len() < 2 {
            return Err("Select at least two PDFs to merge".to_string());
        }
        // Start with visible Library files in display order, then any hidden checked files.
        let checked_set: HashSet<&PathBuf> = self.library.checked_files.iter().collect();
        let mut ordered = Vec::new();
        for doc in &self.documents {
            if checked_set.contains(&doc.path) {
                ordered.push(doc.path.clone());
            }
        }
        for checked in &self.library.checked_files {
            if !ordered.contains(checked) {
                ordered.push(checked.clone());
            }
        }
        self.merge_session = Some(MergeSession::new(ordered));
        self.prepared_merge = None;
        self.screen = AppScreen::MergeWorkspace;
        Ok(())
    }

    pub fn open_merge_from_tools_launcher(&mut self, picked_files: Vec<PathBuf>) {
        self.merge_session = Some(MergeSession::new(picked_files));
        self.prepared_merge = None;
        self.screen = AppScreen::MergeWorkspace;
    }

    pub fn reorder_merge_move_earlier(&mut self, index: usize) {
        if let Some(session) = self.merge_session.as_mut() {
            session.move_earlier(index);
        }
    }

    pub fn run_merge<S: MalwareScanner, E: PdfEngine>(
        &mut self,
        catalog: &mut Catalog,
        checker: &DocumentChecker<S>,
        engine: &E,
        temp_store: &TempJobStore,
        confirmations: &[OneTimeConfirmation],
    ) -> Result<(), WorkflowError> {
        let Some(session) = self.merge_session.as_mut() else {
            return Err(WorkflowError::NotEnoughInputs);
        };
        let prepared =
            session.check_and_prepare(Some(catalog), checker, engine, temp_store, confirmations)?;
        self.prepared_merge = Some(prepared);
        Ok(())
    }

    pub fn save_prepared_merge(&mut self, dest: &Path) -> Result<(), WorkflowError> {
        let Some(prepared) = self.prepared_merge.as_mut() else {
            return Err(WorkflowError::NoPreparedOutput);
        };
        prepared.save_as(dest)
    }

    pub fn back_to_library(&mut self) {
        if let Some(prepared) = self.prepared_merge.take() {
            prepared.discard();
        }
        self.merge_session = None;
        self.screen = AppScreen::Library;
    }

    pub fn checked_set(&self) -> HashSet<&PathBuf> {
        self.library.checked_files.iter().collect()
    }
}

impl Default for AppController {
    fn default() -> Self {
        Self::new()
    }
}
