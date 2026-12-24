mod context_menu;
mod convert;
mod optimize;
mod organize;
mod phone;
mod reader;
mod settings;

use crate::theme::Palette;
use context_menu::{ContextMenuState, ContextMenuTarget};
use directories::ProjectDirs;
use gpui::{
    Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use tss_catalog::{Catalog, DocumentRecord, SourceRecord};
use tss_checks::{ClamScanAdapter, DocumentChecker, OneTimeConfirmation};
use tss_core::protection::{ProtectedCopyChoice, SignedInputConfirmation};
use tss_core::{ActionKind, CheckStatus, DocumentFormat, JobTempDir, TempJobStore};
use tss_engines::conversions::{JpgToPdfMode, PdfToJpgMode, PptxExportMode};
use tss_engines::ocr::OcrLanguagePackManager;
use tss_engines::{DefaultPdfEngine, PageRef, QpdfEngine, render_pdf_page_png};
use tss_i18n::{Language, TextKey, t};
use tss_settings::{LibraryViewMode, ListDensity, Settings, SettingsCategory, SettingsStore};
use tss_ui::{AppController, AppScreen, ConvertRoute, LayoutMode, OptimizeMode, OrganizeMode};
use tss_workflows::WorkflowError;
use tss_workflows::ocr::OcrSession;
use tss_workflows::organize::{PreparedSingleOutput, PreparedSplit};
use tss_workflows::phone::PhoneReceiveSession;
use tss_workflows::reader::ReaderSession;

pub(crate) const SIX_TAGS: [(&str, u32); 6] = [
    ("Urgent", 0xd1242f),
    ("For review", 0xbf8700),
    ("Circular", 0x0969da),
    ("Finance", 0x1a7f37),
    ("Signed", 0x8250df),
    ("Archive", 0x6e7781),
];

#[derive(Debug, Clone, Default)]
pub(crate) struct CachedEngineStatus {
    pub qpdf_available: bool,
    pub tesseract_available: bool,
    pub libreoffice_available: bool,
    pub clamav_ready: bool,
    pub clamav_engine_version: String,
    pub clamav_defs_version: String,
    pub installed_ocr_packs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortColumn {
    Name,
    Size,
    Modified,
}

pub struct TssDesktopApp {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) data_dir: PathBuf,
    pub(crate) controller: AppController,
    pub(crate) catalog: Catalog,
    pub(crate) settings_store: SettingsStore,
    pub(crate) temp_store: TempJobStore,
    pub(crate) sources: Vec<SourceRecord>,
    pub(crate) active_source_filter: Option<PathBuf>,
    pub(crate) active_format_filter: Option<DocumentFormat>,
    pub(crate) active_tag_filter: Option<String>,
    pub(crate) search_query: String,
    pub(crate) search_focused: bool,
    pub(crate) reader_find_query: String,
    pub(crate) reader_find_index: usize,
    pub(crate) settings_search_query: String,
    pub(crate) sort_column: SortColumn,
    pub(crate) sort_ascending: bool,
    pub(crate) view_mode: LibraryViewMode,
    pub(crate) is_busy: bool,
    pub(crate) busy_filename: Option<String>,
    pub(crate) active_check_id: u64,
    pub(crate) cached_engines: CachedEngineStatus,
    pub(crate) status_message: Option<String>,
    pub(crate) pending_confirmation: Option<(PathBuf, String, ActionKind)>,
    pub(crate) pending_signed_confirmation: Option<SignedInputConfirmation>,
    pub(crate) confirmed_signed_input: Option<SignedInputConfirmation>,
    pub(crate) allow_unprotected_copy: bool,
    pub(crate) reader: Option<ReaderSession>,
    pub(crate) reader_preview_dir: Option<JobTempDir>,
    pub(crate) reader_preview_png: Option<PathBuf>,
    pub(crate) undo_settings: Option<Settings>,
    // Organize state (Split / Remove / Extract / Reorder)
    pub(crate) organize_source: Option<PathBuf>,
    pub(crate) organize_page_count: usize,
    pub(crate) split_boundaries: BTreeSet<usize>,
    pub(crate) marked_pages: BTreeSet<usize>,
    pub(crate) reorder_plan: Vec<PageRef>,
    pub(crate) prepared_split: Option<PreparedSplit>,
    pub(crate) prepared_single: Option<PreparedSingleOutput>,
    // Optimize state (Compress / Repair / OCR)
    pub(crate) optimize_source: Option<PathBuf>,
    pub(crate) optimize_result_summary: Option<String>,
    pub(crate) ocr_session: Option<OcrSession>,
    pub(crate) ocr_selected_page: usize,
    pub(crate) ocr_languages: BTreeSet<String>,
    pub(crate) ocr_preview_dir: Option<JobTempDir>,
    pub(crate) ocr_preview_png: Option<PathBuf>,
    pub(crate) ocr_compact_show_result: bool,
    // Convert state (all 10 routes)
    pub(crate) convert_inputs: Vec<PathBuf>,
    pub(crate) convert_html_assets: Vec<PathBuf>,
    pub(crate) excel_fit_to_width: bool,
    pub(crate) jpg_to_pdf_mode: JpgToPdfMode,
    pub(crate) pdf_to_jpg_mode: PdfToJpgMode,
    pub(crate) pptx_mode: PptxExportMode,
    pub(crate) convert_result_summary: Option<String>,
    pub(crate) convert_prepared_file: Option<PathBuf>,
    // Phone Receive state
    pub(crate) phone_session: Option<PhoneReceiveSession>,
    pub(crate) phone_status: Option<String>,
    // Context menu state
    pub(crate) context_menu: Option<ContextMenuState>,
}

impl TssDesktopApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let data_dir = ProjectDirs::from("org", "tsswork", "TSS-PDF")
            .map(|p| p.data_local_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".tss-pdf-data"));

        let settings_store = SettingsStore::new(data_dir.join("settings.json"));
        let settings = settings_store.load().unwrap_or_default();
        let temp_store =
            TempJobStore::new(data_dir.join("jobs")).expect("failed to initialize temp job store");
        let _ = temp_store.cleanup_abandoned_jobs();

        let catalog =
            Catalog::open(&data_dir.join("catalog.sqlite")).expect("failed to open SQLite catalog");
        let sources = catalog.list_sources().unwrap_or_default();
        let documents = catalog.list_documents().unwrap_or_default();
        let view_mode = settings.default_library_view;
        let ocr_languages: BTreeSet<String> =
            settings.default_ocr_languages.iter().cloned().collect();

        let mut controller = AppController::from_settings(settings.clone(), 1366);
        controller.discovery_options.enabled_formats = settings.discovered_formats;
        controller.documents = documents;

        let mut app = Self {
            focus_handle,
            data_dir,
            controller,
            catalog,
            settings_store,
            temp_store,
            sources,
            active_source_filter: None,
            active_format_filter: None,
            active_tag_filter: None,
            search_query: String::new(),
            search_focused: false,
            reader_find_query: String::new(),
            reader_find_index: 0,
            settings_search_query: String::new(),
            sort_column: SortColumn::Name,
            sort_ascending: true,
            view_mode,
            is_busy: false,
            busy_filename: None,
            active_check_id: 0,
            cached_engines: CachedEngineStatus::default(),
            status_message: None,
            pending_confirmation: None,
            pending_signed_confirmation: None,
            confirmed_signed_input: None,
            allow_unprotected_copy: false,
            reader: None,
            reader_preview_dir: None,
            reader_preview_png: None,
            undo_settings: None,
            organize_source: None,
            organize_page_count: 0,
            split_boundaries: BTreeSet::new(),
            marked_pages: BTreeSet::new(),
            reorder_plan: Vec::new(),
            prepared_split: None,
            prepared_single: None,
            optimize_source: None,
            optimize_result_summary: None,
            ocr_session: None,
            ocr_selected_page: 1,
            ocr_languages,
            ocr_preview_dir: None,
            ocr_preview_png: None,
            ocr_compact_show_result: false,
            convert_inputs: Vec::new(),
            convert_html_assets: Vec::new(),
            excel_fit_to_width: false,
            jpg_to_pdf_mode: JpgToPdfMode::OneCombinedPdf,
            pdf_to_jpg_mode: PdfToJpgMode::SeparateImages,
            pptx_mode: PptxExportMode::EditableSlides,
            convert_result_summary: None,
            convert_prepared_file: None,
            phone_session: None,
            phone_status: None,
            context_menu: None,
        };
        app.refresh_engine_status_async(cx);
        app
    }

    pub(crate) fn refresh_engine_status_async(&mut self, cx: &mut Context<Self>) {
        let db_dir = self.clamav_db_dir();
        let data_dir = self.data_dir.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let status = bg
                .spawn(async move {
                    use tss_checks::MalwareScanner;
                    let scanner = ClamScanAdapter::with_database_dir(db_dir);
                    let cfg = scanner.config_identity();
                    let clamav_ready = scanner.has_usable_definitions();
                    let qpdf_available = QpdfEngine::system_default().is_available();
                    let tesseract_available =
                        tss_engines::ocr::TesseractAdapter::system_default().is_available();
                    let libreoffice_available =
                        tss_engines::office::LibreOfficeAdapter::system_default().is_available();
                    let mut packs: Vec<String> =
                        OcrLanguagePackManager::new(data_dir.join("tessdata"))
                            .map(|m| m.installed_packs().into_iter().collect())
                            .unwrap_or_default();
                    packs.sort();
                    CachedEngineStatus {
                        qpdf_available,
                        tesseract_available,
                        libreoffice_available,
                        clamav_ready,
                        clamav_engine_version: cfg.engine_version,
                        clamav_defs_version: cfg.definitions_version,
                        installed_ocr_packs: packs,
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.cached_engines = status;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn clamav_db_dir(&self) -> PathBuf {
        let user_db = self.data_dir.join("clamav");
        if ClamScanAdapter::with_database_dir(user_db.clone()).has_usable_definitions() {
            return user_db;
        }
        if let Ok(env_db) = std::env::var("TSS_PDF_CLAMAV_DB") {
            let p = PathBuf::from(env_db);
            if ClamScanAdapter::with_database_dir(p.clone()).has_usable_definitions() {
                return p;
            }
        }
        PathBuf::from("/var/lib/clamav")
    }

    pub(crate) fn scanner(&self) -> ClamScanAdapter {
        ClamScanAdapter::with_database_dir(self.clamav_db_dir())
    }

    pub(crate) fn pack_manager(&self) -> OcrLanguagePackManager {
        let user_dir = self.data_dir.join("tessdata");
        if let Ok(mgr) = OcrLanguagePackManager::new(user_dir.clone())
            && !mgr.installed_packs().is_empty()
        {
            return mgr;
        }
        if let Ok(env_dir) = std::env::var("TSS_PDF_TESSDATA_DIR") {
            let p = PathBuf::from(env_dir);
            if p.is_dir()
                && let Ok(mgr) = OcrLanguagePackManager::new(p)
            {
                return mgr;
            }
        }
        OcrLanguagePackManager::new(user_dir).expect("failed to init tessdata dir")
    }

    pub(crate) fn save_settings(&self) {
        let _ = self.settings_store.save(&self.controller.settings);
    }

    pub(crate) fn reload_catalog_state(&mut self) {
        self.sources = self.catalog.list_sources().unwrap_or_default();
        self.controller.documents = self.catalog.list_documents().unwrap_or_default();
    }

    pub(crate) fn open_convert_for_path(&mut self, path: &Path) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let route = match ext.as_str() {
            "xls" | "xlsx" => ConvertRoute::ExcelToPdf,
            "doc" | "docx" => ConvertRoute::WordToPdf,
            "ppt" | "pptx" => ConvertRoute::PowerPointToPdf,
            "jpg" | "jpeg" => ConvertRoute::JpgToPdf,
            "htm" | "html" => ConvertRoute::HtmlToPdf,
            _ => ConvertRoute::PdfToWord,
        };
        self.convert_inputs = vec![path.to_path_buf()];
        self.convert_result_summary = None;
        self.convert_prepared_file = None;
        self.controller.screen = AppScreen::ConvertWorkspace(route);
    }

    pub(crate) fn enable_all_discovered_formats(&mut self, cx: &mut Context<Self>) {
        let all = [
            DocumentFormat::Pdf,
            DocumentFormat::WordDoc,
            DocumentFormat::WordDocx,
            DocumentFormat::ExcelXls,
            DocumentFormat::ExcelXlsx,
            DocumentFormat::PowerPointPpt,
            DocumentFormat::PowerPointPptx,
            DocumentFormat::Jpeg,
            DocumentFormat::Html,
        ];
        for fmt in all {
            self.controller.settings.discovered_formats.insert(fmt);
        }
        self.controller.discovery_options.enabled_formats =
            self.controller.settings.discovered_formats.clone();
        self.save_settings();
        self.rescan_all_locations_async(cx);
    }

    pub(crate) fn refresh_location_async(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        let db_path = self.data_dir.join("catalog.sqlite");
        let opts = self.controller.discovery_options.clone();
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let _ = bg
                .spawn(async move {
                    if let Ok(mut cat) = Catalog::open(&db_path) {
                        let _ = cat.refresh_location(&dir, &opts);
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.reload_catalog_state();
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn rescan_all_locations_async(&mut self, cx: &mut Context<Self>) {
        let roots: Vec<PathBuf> = self.sources.iter().map(|s| s.root_path.clone()).collect();
        if roots.is_empty() {
            cx.notify();
            return;
        }
        let db_path = self.data_dir.join("catalog.sqlite");
        let opts = self.controller.discovery_options.clone();
        let bg = cx.background_executor().clone();
        self.status_message = Some(format!(
            "⏳ Rescanning {} library location(s) for updated file types...",
            roots.len()
        ));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let total_added = bg
                .spawn(async move {
                    let mut cat = match Catalog::open(&db_path) {
                        Ok(c) => c,
                        Err(_) => return 0usize,
                    };
                    let mut count = 0usize;
                    for root in &roots {
                        if let Ok(found) = cat.refresh_location(root, &opts) {
                            count += found.discovered;
                        }
                    }
                    count
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.reload_catalog_state();
                app.status_message = Some(format!(
                    "Library updated — {total_added} matching document(s) indexed."
                ));
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn active_or_first_checked_file(&self) -> Option<PathBuf> {
        if let Some(first) = self.controller.library.checked_files.first() {
            Some(first.clone())
        } else {
            self.controller.library.active_row.clone()
        }
    }

    fn filtered_documents(&self) -> Vec<DocumentRecord> {
        let mut docs: Vec<DocumentRecord> = self
            .controller
            .documents
            .iter()
            .filter(|doc| {
                if let Some(src) = &self.active_source_filter
                    && !doc.path.starts_with(src)
                {
                    return false;
                }
                if let Some(fmt) = self.active_format_filter
                    && doc.format != fmt
                {
                    return false;
                }
                if let Some(tag) = &self.active_tag_filter
                    && !doc.tags.iter().any(|t| t == tag)
                {
                    return false;
                }
                let q = self.search_query.trim().to_lowercase();
                if !q.is_empty() && !doc.name.to_lowercase().contains(&q) {
                    return false;
                }
                true
            })
            .cloned()
            .collect();

        docs.sort_by(|a, b| {
            let ord = match self.sort_column {
                SortColumn::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortColumn::Size => a.size_bytes.cmp(&b.size_bytes),
                SortColumn::Modified => a.modified_epoch_secs.cmp(&b.modified_epoch_secs),
            };
            if self.sort_ascending {
                ord
            } else {
                ord.reverse()
            }
        });
        docs
    }

    pub(crate) fn refresh_reader_preview(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.reader.as_ref() else {
            self.reader_preview_png = None;
            return;
        };
        if r.format != DocumentFormat::Pdf {
            self.reader_preview_png = if r.format == DocumentFormat::Jpeg {
                Some(r.readable_path.clone())
            } else {
                None
            };
            return;
        }
        if self.reader_preview_dir.is_none() {
            self.reader_preview_dir = self.temp_store.create_job_dir("reader-png").ok();
        }
        let Some(dir_path) = self.reader_preview_dir.as_ref().map(|d| d.path.clone()) else {
            return;
        };
        let pdf_path = r.readable_path.clone();
        let page = r.current_page;
        let dpi = ((r.zoom_percent as u32) * 144 / 100).clamp(72, 240);
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let png = bg
                .spawn(async move {
                    render_pdf_page_png(&pdf_path, page, dpi, &dir_path)
                        .ok()
                        .flatten()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app
                    .reader
                    .as_ref()
                    .is_some_and(|cur| cur.current_page == page)
                {
                    app.reader_preview_png = png;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn refresh_ocr_preview(&mut self, cx: &mut Context<Self>) {
        let pdf_path = self
            .ocr_session
            .as_ref()
            .map(|s| s.snapshot_path.clone())
            .or_else(|| self.optimize_source.clone());
        let Some(pdf_path) = pdf_path else {
            self.ocr_preview_png = None;
            return;
        };
        if self.ocr_preview_dir.is_none() {
            self.ocr_preview_dir = self.temp_store.create_job_dir("ocr-png").ok();
        }
        let Some(dir_path) = self.ocr_preview_dir.as_ref().map(|d| d.path.clone()) else {
            return;
        };
        let page = self.ocr_selected_page;
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let png = bg
                .spawn(async move {
                    render_pdf_page_png(&pdf_path, page, 144, &dir_path)
                        .ok()
                        .flatten()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.ocr_selected_page == page {
                    app.ocr_preview_png = png;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ch = event.keystroke.key_char.as_deref();

        if key == "escape" && self.context_menu.is_some() {
            self.close_context_menu(cx);
            return;
        }

        match self.controller.screen {
            AppScreen::Library => {
                if self.search_focused {
                    match key {
                        "backspace" => {
                            self.search_query.pop();
                        }
                        "escape" | "enter" => {
                            self.search_focused = false;
                        }
                        _ => {
                            if let Some(s) = ch
                                && !event.keystroke.modifiers.control
                                && !event.keystroke.modifiers.platform
                            {
                                self.search_query.push_str(s);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                let docs = self.filtered_documents();
                match key {
                    "down" => {
                        if !docs.is_empty() {
                            let next = self
                                .controller
                                .library
                                .active_row
                                .as_ref()
                                .and_then(|cur| docs.iter().position(|d| &d.path == cur))
                                .map(|i| (i + 1).min(docs.len() - 1))
                                .unwrap_or(0);
                            self.controller.library.active_row = Some(docs[next].path.clone());
                            cx.notify();
                        }
                    }
                    "up" => {
                        if !docs.is_empty() {
                            let prev = self
                                .controller
                                .library
                                .active_row
                                .as_ref()
                                .and_then(|cur| docs.iter().position(|d| &d.path == cur))
                                .map(|i| i.saturating_sub(1))
                                .unwrap_or(0);
                            self.controller.library.active_row = Some(docs[prev].path.clone());
                            cx.notify();
                        }
                    }
                    "space" | "enter" => {
                        if let Some(path) = self.controller.library.active_row.clone() {
                            self.open_in_reader(&path, None, cx);
                        }
                    }
                    "/" => {
                        self.search_focused = true;
                        cx.notify();
                    }
                    "escape" => {
                        if !self.search_query.is_empty() {
                            self.search_query.clear();
                        } else if self.controller.layout == LayoutMode::CompactDrawer {
                            self.controller.details_drawer_open = false;
                        }
                        cx.notify();
                    }
                    _ => {}
                }
            }
            AppScreen::Reader => match key {
                "backspace" => {
                    self.reader_find_query.pop();
                    self.reader_find_index = 0;
                    cx.notify();
                }
                "escape" => {
                    self.reader_find_query.clear();
                    self.reader_find_index = 0;
                    cx.notify();
                }
                "right" => {
                    if let Some(r) = self.reader.as_mut() {
                        let next = (r.current_page + 1).min(r.page_count);
                        r.go_to_page(next);
                    }
                    self.refresh_reader_preview(cx);
                    cx.notify();
                }
                "left" => {
                    if let Some(r) = self.reader.as_mut() {
                        let prev = r.current_page.saturating_sub(1).max(1);
                        r.go_to_page(prev);
                    }
                    self.refresh_reader_preview(cx);
                    cx.notify();
                }
                _ => {
                    if let Some(s) = ch
                        && !event.keystroke.modifiers.control
                        && !event.keystroke.modifiers.platform
                    {
                        self.reader_find_query.push_str(s);
                        self.reader_find_index = 0;
                        cx.notify();
                    }
                }
            },
            AppScreen::Settings(_) => match key {
                "backspace" => {
                    self.settings_search_query.pop();
                    cx.notify();
                }
                "escape" => {
                    self.settings_search_query.clear();
                    cx.notify();
                }
                _ => {
                    if let Some(s) = ch
                        && !event.keystroke.modifiers.control
                        && !event.keystroke.modifiers.platform
                    {
                        self.settings_search_query.push_str(s);
                        cx.notify();
                    }
                }
            },
            _ => {}
        }
    }

    pub(crate) fn batch_check_targets(&mut self, targets: Vec<PathBuf>, cx: &mut Context<Self>) {
        if targets.is_empty() {
            self.status_message = Some("No files selected for malware check.".to_string());
            return;
        }
        if self.is_busy {
            return;
        }
        self.is_busy = true;
        self.status_message = Some(format!(
            "⏳ Checking {} file(s) with ClamAV in background...",
            targets.len()
        ));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let summary = bg
                .spawn(async move {
                    let mut cat = Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store);
                    let mut clean = 0usize;
                    let mut incomplete = 0usize;
                    let mut threats = 0usize;
                    for path in &targets {
                        match checker.check_for_action(
                            cat.as_mut(),
                            path,
                            ActionKind::Preview,
                            None,
                        ) {
                            Ok(tss_checks::OpeningDecision::Permitted { .. }) => clean += 1,
                            Ok(tss_checks::OpeningDecision::NeedsConfirmation { .. }) => {
                                incomplete += 1;
                            }
                            Ok(tss_checks::OpeningDecision::BlockedThreat { .. }) => threats += 1,
                            _ => incomplete += 1,
                        }
                    }
                    format!(
                        "Checked {} file(s): {} clean · {} incomplete · {} threat(s)",
                        targets.len(),
                        clean,
                        incomplete,
                        threats
                    )
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.is_busy = false;
                app.reload_catalog_state();
                app.status_message = Some(summary);
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn prompt_add_location(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select a folder to add to TSS PDF Library".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(folder) = paths.into_iter().next()
            {
                let params = this.update(cx, |app, cx| {
                    app.is_busy = true;
                    app.busy_filename = Some(file_label(&folder));
                    app.status_message = Some(format!("⏳ Indexing {}...", folder.display()));
                    cx.notify();
                    (
                        app.data_dir.join("catalog.sqlite"),
                        app.controller.discovery_options.clone(),
                        cx.background_executor().clone(),
                    )
                });
                if let Ok((db_path, opts, bg)) = params {
                    let folder_bg = folder.clone();
                    let res = bg
                        .spawn(async move {
                            let mut cat = Catalog::open(&db_path).map_err(|e| e.to_string())?;
                            cat.add_location(&folder_bg, &opts)
                                .map(|(_, r)| r.discovered)
                                .map_err(|e| e.to_string())
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        app.is_busy = false;
                        app.busy_filename = None;
                        match res {
                            Ok(count) => {
                                app.reload_catalog_state();
                                app.status_message =
                                    Some(format!("Indexed {} ({count} file(s))", folder.display()));
                            }
                            Err(e) => {
                                app.status_message = Some(format!("Could not add location: {e}"));
                            }
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn prompt_add_files_for_merge(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Choose two or more PDFs to merge".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let _ = this.update(cx, |app, cx| {
                    app.controller.open_merge_from_tools_launcher(paths);
                    app.pending_confirmation = None;
                    app.status_message = Some("Review file order and click Merge PDFs".to_string());
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn execute_merge(
        &mut self,
        confirmation: Option<OneTimeConfirmation>,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy {
            return;
        }
        let Some(sources) = self
            .controller
            .merge_session
            .as_ref()
            .map(|s| s.ordered_sources.clone())
        else {
            self.status_message = Some("Select at least two PDFs to merge.".to_string());
            return;
        };

        self.active_check_id = self.active_check_id.wrapping_add(1);
        let check_id = self.active_check_id;
        self.is_busy = true;
        self.busy_filename = Some(format!("{} PDFs", sources.len()));
        self.status_message = Some(format!(
            "⏳ Checking & merging {} PDFs in background...",
            sources.len()
        ));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let confs: Vec<OneTimeConfirmation> = confirmation.into_iter().collect();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let res = bg
                .spawn(async move {
                    let mut cat = Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let mut session = tss_workflows::MergeSession::new(sources);
                    let qpdf = QpdfEngine::system_default();
                    if qpdf.is_available() {
                        session.check_and_prepare(
                            cat.as_mut(),
                            &checker,
                            &qpdf,
                            &temp_store,
                            &confs,
                        )
                    } else {
                        let engine = DefaultPdfEngine;
                        session.check_and_prepare(
                            cat.as_mut(),
                            &checker,
                            &engine,
                            &temp_store,
                            &confs,
                        )
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != check_id {
                    if let Ok(prep) = res {
                        prep.discard();
                    }
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                app.reload_catalog_state();
                match res {
                    Ok(prepared) => {
                        app.pending_confirmation = None;
                        let pages = prepared.page_count;
                        app.controller.prepared_merge = Some(prepared);
                        app.status_message = Some(format!(
                            "Merged copy ready ({pages} pages). Click Save As to save a separate file."
                        ));
                    }
                    Err(WorkflowError::ConfirmationRequired { path, sha256, .. }) => {
                        app.pending_confirmation =
                            Some((path.clone(), sha256, ActionKind::MergePdfs));
                        app.status_message = Some(format!(
                            "Check incomplete for {}. Confirm one-time override or cancel.",
                            file_label(&path)
                        ));
                    }
                    Err(WorkflowError::ThreatBlocked { path, threat_name }) => {
                        app.pending_confirmation = None;
                        app.status_message = Some(format!(
                            "BLOCKED: Threat '{threat_name}' detected in {}.",
                            path.display()
                        ));
                    }
                    Err(e) => {
                        app.pending_confirmation = None;
                        app.status_message = Some(format!("Merge failed: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn prompt_save_merge(&mut self, cx: &mut Context<Self>) {
        let suggested_dir = self
            .controller
            .prepared_merge
            .as_ref()
            .and_then(|p| p.source_paths.first())
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));

        let rx = cx.prompt_for_new_path(&suggested_dir, Some("Merged-document.pdf"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    match app.controller.save_prepared_merge(&dest) {
                        Ok(()) => {
                            if let Some(parent) = dest.parent() {
                                app.refresh_location_async(parent.to_path_buf(), cx);
                            }
                            app.status_message = Some(format!("Saved to {}", dest.display()));
                        }
                        Err(e) => {
                            app.status_message =
                                Some(format!("Save failed (prepared copy kept): {e}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn cancel_active_check(&mut self) {
        self.active_check_id = self.active_check_id.wrapping_add(1);
        self.is_busy = false;
        self.busy_filename = None;
        self.status_message = Some("Document check cancelled.".to_string());
    }

    pub(crate) fn open_in_reader(
        &mut self,
        path: &Path,
        confirmation: Option<OneTimeConfirmation>,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy {
            return;
        }
        self.active_check_id = self.active_check_id.wrapping_add(1);
        let check_id = self.active_check_id;
        let fname = file_label(path);
        self.is_busy = true;
        self.busy_filename = Some(fname.clone());
        self.status_message = Some(format!("⏳ Checking {fname} with ClamAV..."));
        cx.notify();

        let path_owned = path.to_path_buf();
        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let result = bg
                .spawn(async move {
                    let mut cat = Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let engine = DefaultPdfEngine;
                    ReaderSession::open(
                        cat.as_mut(),
                        &checker,
                        &engine,
                        None,
                        &temp_store,
                        &path_owned,
                        false,
                        confirmation.as_ref(),
                    )
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != check_id {
                    // User cancelled while ClamAV was running; discard this opening.
                    if let Ok(session) = result {
                        session.close();
                    }
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                match result {
                    Ok(session) => {
                        app.pending_confirmation = None;
                        app.reader = Some(session);
                        app.controller.screen = AppScreen::Reader;
                        app.reload_catalog_state();
                        app.status_message = None;
                        app.refresh_reader_preview(cx);
                    }
                    Err(WorkflowError::ConfirmationRequired { path, sha256, .. }) => {
                        app.pending_confirmation =
                            Some((path.clone(), sha256, ActionKind::OpenReader));
                        app.status_message = Some(format!(
                            "Check incomplete for {}. Confirm Open anyway or Cancel.",
                            file_label(&path)
                        ));
                        app.reload_catalog_state();
                    }
                    Err(WorkflowError::ThreatBlocked { path, threat_name }) => {
                        app.pending_confirmation = None;
                        app.status_message = Some(format!(
                            "BLOCKED: Threat '{threat_name}' detected in {}.",
                            path.display()
                        ));
                        app.reload_catalog_state();
                    }
                    Err(e) => {
                        app.status_message = Some(format!("Could not open document: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn protected_copy_choice(&self) -> Option<ProtectedCopyChoice> {
        self.allow_unprotected_copy
            .then_some(ProtectedCopyChoice::SaveWithoutPassword {
                explicit_confirmation: true,
            })
    }

    pub(crate) fn render_signed_confirmation_banner(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let pending = self.pending_signed_confirmation.as_ref()?;
        let names = pending
            .confirmed_paths
            .iter()
            .map(|f| file_label(f))
            .collect::<Vec<_>>()
            .join(", ");
        let confirm_payload = pending.clone();
        Some(
            div()
                .w_full()
                .px_4()
                .py_2()
                .bg(p.warning)
                .text_color(p.accent_text)
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(format!(
                    "⚠ Digital signature detected in {names}. Continuing will create a separate unsigned copy (original remains untouched)."
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .id("signed-confirm-btn")
                                .px_3()
                                .py_1()
                                .rounded_sm()
                                .bg(p.surface)
                                .text_color(p.text)
                                .cursor_pointer()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.confirmed_signed_input = Some(confirm_payload.clone());
                                    app.pending_signed_confirmation = None;
                                    app.status_message = Some(
                                        "Unsigned copy confirmed. Click the action button again to proceed."
                                            .to_string(),
                                    );
                                    cx.notify();
                                }))
                                .child("Confirm unsigned copy"),
                        )
                        .child(
                            div()
                                .id("signed-cancel-btn")
                                .px_3()
                                .py_1()
                                .rounded_sm()
                                .border_1()
                                .border_color(p.accent_text)
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.pending_signed_confirmation = None;
                                    app.confirmed_signed_input = None;
                                    app.status_message =
                                        Some("Cancelled — signed original untouched.".to_string());
                                    cx.notify();
                                }))
                                .child("Cancel"),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(crate) fn render_workspace_busy_banner(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.is_busy {
            return None;
        }
        let target = self
            .busy_filename
            .clone()
            .unwrap_or_else(|| "document".to_string());
        Some(
            div()
                .w_full()
                .px_4()
                .py_2()
                .bg(p.accent)
                .text_color(p.accent_text)
                .flex()
                .items_center()
                .justify_between()
                .child(format!(
                    "⏳ Running offline Document Checks & processing {target}... (UI remains responsive)"
                ))
                .child(
                    div()
                        .id("workspace-cancel-busy")
                        .px_3()
                        .py_1()
                        .rounded_sm()
                        .border_1()
                        .border_color(p.accent_text)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.active_check_id = app.active_check_id.wrapping_add(1);
                            app.is_busy = false;
                            app.busy_filename = None;
                            app.status_message = Some("Cancelled current operation.".to_string());
                            cx.notify();
                        }))
                        .child("Cancel"),
                )
                .into_any_element(),
        )
    }

    fn render_first_launch(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.controller.label(TextKey::FirstLaunchChooseLanguage);
        let cont = self.controller.label(TextKey::ContinueToLibrary);

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(p.bg)
            .text_color(p.text)
            .gap_6()
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("TSS PDF v1.0"),
            )
            .child(div().text_lg().text_color(p.text_muted).child(title))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_4()
                    .children(Language::ALL.iter().copied().map(|lang| {
                        let selected = self.controller.settings.language == lang;
                        div()
                            .id(SharedString::from(format!("lang-{}", lang.code())))
                            .px_6()
                            .py_3()
                            .rounded_md()
                            .border_1()
                            .border_color(if selected { p.accent } else { p.border })
                            .bg(if selected { p.accent } else { p.surface })
                            .text_color(if selected { p.accent_text } else { p.text })
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.controller.settings.language = lang;
                                cx.notify();
                            }))
                            .child(lang.native_name())
                    })),
            )
            .child(
                div()
                    .id("continue-to-library")
                    .px_6()
                    .py_2()
                    .rounded_md()
                    .bg(p.accent)
                    .text_color(p.accent_text)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        let lang = app.controller.settings.language;
                        app.controller.complete_first_launch(lang);
                        app.save_settings();
                        cx.notify();
                    }))
                    .child(cont),
            )
    }

    fn render_library(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let is_compact = self.controller.layout == LayoutMode::CompactDrawer;
        let sidebar_w = if is_compact { px(180.0) } else { px(220.0) };
        let docs = self.filtered_documents();
        let (total_checked, hidden_checked) = self.controller.selection_summary();

        let scope_label = self
            .active_source_filter
            .as_ref()
            .map(|s| file_label(s))
            .unwrap_or_else(|| t(lang, TextKey::AllFiles).to_string());

        let toolbar = div()
            .h(px(44.0))
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(format!(
                "{} / {}",
                t(lang, TextKey::AppTitle),
                scope_label
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("lib-search-box")
                            .w(px(230.0))
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(if self.search_focused {
                                p.accent
                            } else {
                                p.border
                            })
                            .bg(p.bg)
                            .text_xs()
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, window, cx| {
                                app.search_focused = true;
                                app.focus_handle.focus(window, cx);
                                cx.notify();
                            }))
                            .child(if self.search_query.is_empty() {
                                format!("🔍 Search in {scope_label} (/)")
                            } else {
                                format!("🔍 {}|", self.search_query)
                            }),
                    )
                    .child(
                        div()
                            .id("toggle-view-mode")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.bg)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.view_mode = match app.view_mode {
                                    LibraryViewMode::List => LibraryViewMode::Grid,
                                    LibraryViewMode::Grid => LibraryViewMode::List,
                                };
                                cx.notify();
                            }))
                            .child(match self.view_mode {
                                LibraryViewMode::List => "List | Grid",
                                LibraryViewMode::Grid => "Grid | List",
                            }),
                    )
                    .child(
                        div()
                            .id("toggle-details")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .bg(if self.controller.details_drawer_open {
                                p.accent
                            } else {
                                p.bg
                            })
                            .text_color(if self.controller.details_drawer_open {
                                p.accent_text
                            } else {
                                p.text
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.controller.details_drawer_open =
                                    !app.controller.details_drawer_open;
                                cx.notify();
                            }))
                            .child(t(lang, TextKey::Details)),
                    ),
            );

        let sidebar = div()
            .w(sidebar_w)
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .border_r_1()
            .border_color(p.border)
            .bg(p.sidebar_bg)
            .p_2()
            .child(
                div()
                    .id("sidebar-nav-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .id("nav-all-files")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .bg(
                                if self.active_source_filter.is_none()
                                    && self.active_format_filter.is_none()
                                    && self.active_tag_filter.is_none()
                                {
                                    p.surface_hover
                                } else {
                                    p.sidebar_bg
                                },
                            )
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.active_source_filter = None;
                                app.active_format_filter = None;
                                app.active_tag_filter = None;
                                cx.notify();
                            }))
                            .child(t(lang, TextKey::AllFiles)),
                    )
                    .child(
                        div()
                            .mt_2()
                            .px_2()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(t(lang, TextKey::Locations)),
                    )
                    .children(self.sources.iter().enumerate().map(|(i, src)| {
                        let root = src.root_path.clone();
                        let root_ctx = src.root_path.clone();
                        let root_rescan = src.root_path.clone();
                        let root_remove = src.root_path.clone();
                        let label = file_label(&src.root_path);
                        let prefix = if src.is_pin { "📌 " } else { "📁 " };
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                                    app.open_context_menu(
                                        event.position,
                                        ContextMenuTarget::Location(root_ctx.clone()),
                                        cx,
                                    );
                                }),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("src-{i}")))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.active_source_filter = Some(root.clone());
                                        cx.notify();
                                    }))
                                    .child(format!("{prefix}{label}")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rescan-{i}")))
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                app.refresh_location_async(root_rescan.clone(), cx);
                                                app.status_message = Some(format!(
                                                    "Refreshing {}...",
                                                    file_label(&root_rescan)
                                                ));
                                                cx.notify();
                                            }))
                                            .child("↻"),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rm-src-{i}")))
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                let _ = app.catalog.remove_location(&root_remove);
                                                if app.active_source_filter.as_ref()
                                                    == Some(&root_remove)
                                                {
                                                    app.active_source_filter = None;
                                                }
                                                app.reload_catalog_state();
                                                app.status_message = Some(format!(
                                                    "Removed {} from library (originals untouched)",
                                                    file_label(&root_remove)
                                                ));
                                                cx.notify();
                                            }))
                                            .child("×"),
                                    ),
                            )
                    }))
                    .child(
                        div()
                            .mt_2()
                            .px_2()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(t(lang, TextKey::Tags)),
                    )
                    .children(SIX_TAGS.iter().enumerate().map(|(i, (name, hex))| {
                        let tag_name = (*name).to_string();
                        div()
                            .id(SharedString::from(format!("tag-{i}")))
                            .px_2()
                            .py_1()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_sm()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.active_tag_filter = Some(tag_name.clone());
                                cx.notify();
                            }))
                            .child(div().size(px(8.0)).rounded_full().bg(rgb(*hex)))
                            .child(*name)
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .border_t_1()
                    .border_color(p.border)
                    .pt_2()
                    .child({
                        let only_pdf = self.controller.settings.discovered_formats.len() <= 1;
                        div()
                            .id("toggle-office-images-btn")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(if only_pdf { p.surface } else { p.surface_hover })
                            .border_1()
                            .border_color(if only_pdf { p.accent } else { p.border })
                            .text_xs()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if only_pdf {
                                    app.enable_all_discovered_formats(cx);
                                } else {
                                    app.controller.settings.discovered_formats.clear();
                                    app.controller
                                        .settings
                                        .discovered_formats
                                        .insert(DocumentFormat::Pdf);
                                    app.controller.discovery_options.enabled_formats =
                                        app.controller.settings.discovered_formats.clone();
                                    app.save_settings();
                                    app.rescan_all_locations_async(cx);
                                }
                            }))
                            .child(if only_pdf {
                                "+ Show Office, JPG & HTML"
                            } else {
                                "✓ Office, JPG & HTML shown"
                            })
                    })
                    .child(
                        div()
                            .id("add-location-btn")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.prompt_add_location(cx);
                            }))
                            .child(format!("+ {}", t(lang, TextKey::AddLocation))),
                    )
                    .child(
                        div()
                            .id("open-settings-btn")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.controller.screen =
                                    AppScreen::Settings(SettingsCategory::GeneralAppearance);
                                cx.notify();
                            }))
                            .child(t(lang, TextKey::Settings)),
                    ),
            );

        // File area header: Add files, Organize, Optimize, Convert, Receive from phone
        let center_header = div()
            .px_3()
            .py_2()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .id("add-files-btn")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.prompt_add_files_for_merge(cx);
                    }))
                    .child(t(lang, TextKey::AddFiles)),
            )
            .child(
                div()
                    .id("tools-organize-btn")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .bg(p.accent)
                    .text_color(p.accent_text)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        if app.controller.library.checked_files.len() >= 2 {
                            let _ = app.controller.open_merge_from_checked();
                        } else if let Some(path) = app.active_or_first_checked_file() {
                            app.open_organize_single(OrganizeMode::Split, &path);
                        } else {
                            app.controller.screen =
                                AppScreen::OrganizeWorkspace(OrganizeMode::Merge);
                        }
                        cx.notify();
                    }))
                    .child(if total_checked >= 2 {
                        format!("{} ({total_checked})", t(lang, TextKey::MergePdfs))
                    } else {
                        t(lang, TextKey::OrganizePdf).to_string()
                    }),
            )
            .child(
                div()
                    .id("tools-optimize-btn")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.optimize_source = app.active_or_first_checked_file();
                        app.optimize_result_summary = None;
                        app.controller.screen = AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                        cx.notify();
                    }))
                    .child(t(lang, TextKey::OcrPdf)),
            )
            .child(
                div()
                    .id("tools-convert-btn")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        if let Some(path) = app.active_or_first_checked_file() {
                            app.open_convert_for_path(&path);
                        } else {
                            app.convert_inputs.clear();
                            app.convert_result_summary = None;
                            app.convert_prepared_file = None;
                            app.controller.screen =
                                AppScreen::ConvertWorkspace(ConvertRoute::WordToPdf);
                        }
                        cx.notify();
                    }))
                    .child(t(lang, TextKey::ConvertToPdf)),
            )
            .children(self.controller.settings.show_receive_from_phone.then(|| {
                div()
                    .id("tools-phone-btn")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.open_phone_receive_screen(cx);
                        cx.notify();
                    }))
                    .child(t(lang, TextKey::ReceiveFromPhone))
            }))
            .child(
                div()
                    .id("batch-check-btn")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        let targets = if !app.controller.library.checked_files.is_empty() {
                            app.controller.library.checked_files.clone()
                        } else {
                            app.controller
                                .library
                                .active_row
                                .clone()
                                .into_iter()
                                .collect()
                        };
                        app.batch_check_targets(targets, cx);
                    }))
                    .child("Check files"),
            )
            .child(
                div()
                    .id("sort-toggle-btn")
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.bg)
                    .text_xs()
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.sort_column = match app.sort_column {
                            SortColumn::Name => SortColumn::Size,
                            SortColumn::Size => SortColumn::Modified,
                            SortColumn::Modified => SortColumn::Name,
                        };
                        cx.notify();
                    }))
                    .child(format!(
                        "Sort: {:?} {}",
                        self.sort_column,
                        if self.sort_ascending { "↑" } else { "↓" }
                    )),
            );

        let file_area = if docs.is_empty() {
            div()
                .id("file-empty")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(p.text_muted)
                .child("No documents match the current view.")
                .child(
                    div()
                        .id("empty-add-location")
                        .px_4()
                        .py_2()
                        .rounded_md()
                        .bg(p.accent)
                        .text_color(p.accent_text)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.prompt_add_location(cx);
                        }))
                        .child(t(lang, TextKey::AddLocation)),
                )
        } else if self.view_mode == LibraryViewMode::Grid {
            div()
                .id("file-grid-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_3()
                .flex()
                .flex_wrap()
                .gap_3()
                .children(docs.iter().enumerate().map(|(i, doc)| {
                    let path = doc.path.clone();
                    let path_ctx = doc.path.clone();
                    let is_active = self.controller.library.active_row.as_ref() == Some(&doc.path);
                    let (status_lbl, status_color) = check_badge(&doc.check_status, lang, p);
                    div()
                        .id(SharedString::from(format!("grid-card-{i}")))
                        .w(px(170.0))
                        .p_3()
                        .rounded_md()
                        .border_1()
                        .border_color(if is_active { p.accent } else { p.border })
                        .bg(if is_active {
                            p.surface_hover
                        } else {
                            p.surface
                        })
                        .flex()
                        .flex_col()
                        .gap_2()
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                            app.controller.library.active_row = Some(path.clone());
                            if event.click_count() >= 2 {
                                app.open_in_reader(&path, None, cx);
                            }
                            cx.notify();
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                                app.controller.library.active_row = Some(path_ctx.clone());
                                app.open_context_menu(
                                    event.position,
                                    ContextMenuTarget::Document(path_ctx.clone()),
                                    cx,
                                );
                            }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.accent)
                                .child(doc.format.display_name()),
                        )
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(doc.name.clone()),
                        )
                        .child(div().text_xs().text_color(status_color).child(status_lbl))
                }))
        } else {
            let row_py = match self.controller.settings.appearance.list_density {
                ListDensity::Compact => px(4.0),
                ListDensity::Standard => px(8.0),
                ListDensity::Comfortable => px(12.0),
            };
            div()
                .id("file-list-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .p_2()
                .gap_1()
                .children(docs.iter().enumerate().map(|(i, doc)| {
                    let path = doc.path.clone();
                    let path_ctx = doc.path.clone();
                    let path_chk = doc.path.clone();
                    let is_active = self.controller.library.active_row.as_ref() == Some(&doc.path);
                    let is_checked = self.controller.library.checked_files.contains(&doc.path);
                    let (status_lbl, status_color) = check_badge(&doc.check_status, lang, p);

                    div()
                        .id(SharedString::from(format!("doc-row-{i}")))
                        .px_3()
                        .py(row_py)
                        .rounded_sm()
                        .flex()
                        .items_center()
                        .justify_between()
                        .bg(if is_active {
                            p.surface_hover
                        } else {
                            p.surface
                        })
                        .border_1()
                        .border_color(if is_active { p.accent } else { p.border })
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, event: &gpui::ClickEvent, _, cx| {
                            app.controller.library.active_row = Some(path.clone());
                            if event.click_count() >= 2 {
                                app.open_in_reader(&path, None, cx);
                            }
                            cx.notify();
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |app, event: &MouseDownEvent, _, cx| {
                                app.controller.library.active_row = Some(path_ctx.clone());
                                app.open_context_menu(
                                    event.position,
                                    ContextMenuTarget::Document(path_ctx.clone()),
                                    cx,
                                );
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("chk-{i}")))
                                        .px_1()
                                        .rounded_sm()
                                        .border_1()
                                        .border_color(p.border)
                                        .bg(if is_checked { p.accent } else { p.bg })
                                        .text_color(if is_checked { p.accent_text } else { p.text })
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.controller.toggle_check(&path_chk);
                                            cx.notify();
                                        }))
                                        .child(if is_checked { "☑" } else { "☐" }),
                                )
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(doc.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(format!("{} KB", doc.size_bytes.div_ceil(1024))),
                                ),
                        )
                        .child(div().text_xs().text_color(status_color).child(status_lbl))
                }))
        };

        let has_filters = self.active_source_filter.is_some()
            || self.active_format_filter.is_some()
            || self.active_tag_filter.is_some()
            || !self.search_query.is_empty();

        let filter_bar = has_filters.then(|| {
            let mut bar = div()
                .px_3()
                .py_1()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .border_b_1()
                .border_color(p.border)
                .bg(p.surface)
                .text_xs();
            if let Some(src) = &self.active_source_filter {
                bar = bar.child(
                    div()
                        .id("chip-clear-src")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(p.surface_hover)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.active_source_filter = None;
                            cx.notify();
                        }))
                        .child(format!("Location: {} ×", file_label(src))),
                );
            }
            if let Some(tag) = &self.active_tag_filter {
                bar = bar.child(
                    div()
                        .id("chip-clear-tag")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(p.surface_hover)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.active_tag_filter = None;
                            cx.notify();
                        }))
                        .child(format!("Tag: {tag} ×")),
                );
            }
            if !self.search_query.is_empty() {
                bar = bar.child(
                    div()
                        .id("chip-clear-search")
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(p.surface_hover)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.search_query.clear();
                            cx.notify();
                        }))
                        .child(format!("Search: '{}' ×", self.search_query)),
                );
            }
            bar.child(
                div()
                    .id("chip-clear-all")
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.active_source_filter = None;
                        app.active_format_filter = None;
                        app.active_tag_filter = None;
                        app.search_query.clear();
                        cx.notify();
                    }))
                    .child("Clear filters"),
            )
        });

        let checking_banner = self.is_busy.then(|| {
            let label = match &self.busy_filename {
                Some(name) => format!(
                    "⏳ {} · {} (ClamAV offline scan)...",
                    t(lang, TextKey::CheckChecking),
                    name
                ),
                None => self
                    .status_message
                    .clone()
                    .unwrap_or_else(|| format!("⏳ {}...", t(lang, TextKey::CheckChecking))),
            };
            div()
                .px_4()
                .py_2()
                .flex()
                .items_center()
                .justify_between()
                .bg(p.accent)
                .text_color(p.accent_text)
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(label))
                .child(
                    div()
                        .id("cancel-checking-banner")
                        .px_3()
                        .py_1()
                        .rounded_sm()
                        .border_1()
                        .border_color(p.accent_text)
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.cancel_active_check();
                            cx.notify();
                        }))
                        .child(t(lang, TextKey::Cancel)),
                )
        });

        let center_pane = div()
            .flex_1()
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .child(center_header)
            .children(checking_banner)
            .children(filter_bar)
            .child(file_area);

        let details_pane = if self.controller.details_drawer_open {
            let active_doc = self
                .controller
                .library
                .active_row
                .as_ref()
                .and_then(|active| self.controller.documents.iter().find(|d| &d.path == active));

            let mut panel = div()
                .id("details-pane-scroll")
                .w(px(300.0))
                .h_full()
                .min_h_0()
                .overflow_y_scroll()
                .border_l_1()
                .border_color(p.border)
                .bg(p.surface)
                .p_3()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(t(lang, TextKey::Details)),
                );

            if total_checked >= 2 {
                panel = panel
                    .child(
                        div()
                            .text_sm()
                            .child(format!("{total_checked} files checked")),
                    )
                    .child(
                        div()
                            .id("details-merge-checked")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Err(e) = app.controller.open_merge_from_checked() {
                                    app.status_message = Some(e);
                                }
                                cx.notify();
                            }))
                            .child(format!("{} ({total_checked})", t(lang, TextKey::MergePdfs))),
                    );
            } else if let Some(doc) = active_doc {
                let open_path = doc.path.clone();
                let split_path = doc.path.clone();
                let compress_path = doc.path.clone();
                let ocr_path = doc.path.clone();
                let (status_lbl, status_color) = check_badge(&doc.check_status, lang, p);
                panel = panel
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(doc.name.clone()),
                    )
                    .child(div().text_xs().text_color(p.text_muted).child(format!(
                        "{} · {} KB",
                        doc.format.display_name(),
                        doc.size_bytes.div_ceil(1024)
                    )))
                    .child(div().text_xs().text_color(status_color).child(status_lbl))
                    .child(
                        div()
                            .id("details-open-reader")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(if self.is_busy { p.warning } else { p.accent })
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.open_in_reader(&open_path, None, cx);
                            }))
                            .child(if self.is_busy {
                                format!("⏳ {}...", t(lang, TextKey::CheckChecking))
                            } else {
                                format!(
                                    "{} / {}",
                                    t(lang, TextKey::Preview),
                                    t(lang, TextKey::Open)
                                )
                            }),
                    )
                    .child(
                        div()
                            .mt_2()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(t(lang, TextKey::Tags)),
                    )
                    .child(div().flex().flex_wrap().gap_1().children(
                        SIX_TAGS.iter().enumerate().map(|(i, (tag_name, hex))| {
                            let has_tag = doc.tags.iter().any(|t| t == tag_name);
                            let doc_path = doc.path.clone();
                            let tag_str = (*tag_name).to_string();
                            div()
                                .id(SharedString::from(format!("assign-tag-{i}")))
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .border_1()
                                .border_color(if has_tag { rgb(*hex) } else { p.border })
                                .bg(if has_tag { p.surface_hover } else { p.bg })
                                .text_xs()
                                .cursor_pointer()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if has_tag {
                                        let _ = app.catalog.remove_tag(&doc_path, &tag_str);
                                    } else {
                                        let _ = app.catalog.assign_tag(&doc_path, &tag_str);
                                    }
                                    app.reload_catalog_state();
                                    cx.notify();
                                }))
                                .child(*tag_name)
                        }),
                    ))
                    .child(
                        div()
                            .mt_2()
                            .border_t_1()
                            .border_color(p.border)
                            .pt_2()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child("Available tools"),
                    )
                    .child(
                        div()
                            .id("details-convert")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(if doc.format == DocumentFormat::Pdf {
                                p.border
                            } else {
                                p.accent
                            })
                            .bg(if doc.format == DocumentFormat::Pdf {
                                p.bg
                            } else {
                                p.accent
                            })
                            .text_color(if doc.format == DocumentFormat::Pdf {
                                p.text
                            } else {
                                p.accent_text
                            })
                            .cursor_pointer()
                            .on_click(cx.listener({
                                let conv_path = doc.path.clone();
                                move |app, _, _, cx| {
                                    app.open_convert_for_path(&conv_path);
                                    cx.notify();
                                }
                            }))
                            .child(if doc.format == DocumentFormat::Pdf {
                                t(lang, TextKey::ConvertFromPdf)
                            } else {
                                t(lang, TextKey::ConvertToPdf)
                            }),
                    )
                    .child(
                        div()
                            .id("details-organize-split")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.open_organize_single(OrganizeMode::Split, &split_path);
                                cx.notify();
                            }))
                            .child(t(lang, TextKey::OrganizePdf)),
                    )
                    .child(
                        div()
                            .id("details-compress")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.optimize_source = Some(compress_path.clone());
                                app.optimize_result_summary = None;
                                app.controller.screen =
                                    AppScreen::OptimizeWorkspace(OptimizeMode::Compress);
                                cx.notify();
                            }))
                            .child(t(lang, TextKey::CompressPdf)),
                    )
                    .child(
                        div()
                            .id("details-ocr")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.optimize_source = Some(ocr_path.clone());
                                app.optimize_result_summary = None;
                                app.controller.screen =
                                    AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                                cx.notify();
                            }))
                            .child(t(lang, TextKey::OcrPdf)),
                    );
            } else {
                panel = panel.child(
                    div()
                        .text_sm()
                        .text_color(p.text_muted)
                        .child("Select a file to see details and eligible tools."),
                );
            }

            if let Some((path, sha, ActionKind::OpenReader)) = self.pending_confirmation.clone() {
                panel = panel.child(
                    div()
                        .id("confirm-open-anyway")
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(p.warning)
                        .text_color(p.accent_text)
                        .cursor_pointer()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let conf = OneTimeConfirmation {
                                file_sha256: sha.clone(),
                                action: ActionKind::OpenReader,
                            };
                            app.open_in_reader(&path, Some(conf), cx);
                        }))
                        .child(t(lang, TextKey::OpenAnyway)),
                );
            }
            Some(panel)
        } else {
            None
        };

        let sel_summary = if hidden_checked > 0 {
            format!(
                "{} files · {} selected ({} outside this view)",
                docs.len(),
                total_checked,
                hidden_checked
            )
        } else {
            format!("{} files · {} selected", docs.len(), total_checked)
        };
        let status_bar = div()
            .h(px(28.0))
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_xs()
            .text_color(p.text_muted)
            .child(sel_summary)
            .child(
                self.status_message
                    .clone()
                    .unwrap_or_else(|| t(lang, TextKey::Activity).to_string()),
            );

        let mut body = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_row()
            .child(sidebar)
            .child(center_pane);
        if let Some(dp) = details_pane {
            body = body.child(dp);
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(toolbar)
            .child(body)
            .child(status_bar)
    }
}

pub(crate) fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

pub(crate) fn check_badge(
    status: &CheckStatus,
    lang: Language,
    p: Palette,
) -> (&'static str, gpui::Rgba) {
    match status {
        CheckStatus::NotChecked => (t(lang, TextKey::CheckNotChecked), p.text_muted),
        CheckStatus::Queued | CheckStatus::Checking => (t(lang, TextKey::CheckChecking), p.accent),
        CheckStatus::NoKnownThreats { .. } => (t(lang, TextKey::CheckNoKnownThreats), p.success),
        CheckStatus::Incomplete { .. } => (t(lang, TextKey::CheckIncomplete), p.warning),
        CheckStatus::ThreatDetected { .. } => (t(lang, TextKey::CheckThreatDetected), p.danger),
    }
}

impl Render for TssDesktopApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width_px: f32 = window.viewport_size().width.into();
        let new_layout = LayoutMode::from_available_width(width_px.max(0.0) as u32);
        if new_layout != self.controller.layout {
            self.controller.resize_window(width_px.max(0.0) as u32);
        }

        let palette = Palette::for_theme(self.controller.settings.appearance.theme);
        let content = match self.controller.screen {
            AppScreen::FirstLaunchLanguagePicker => {
                self.render_first_launch(palette, cx).into_any_element()
            }
            AppScreen::Library => self.render_library(palette, cx).into_any_element(),
            AppScreen::Reader => self.render_reader(palette, cx).into_any_element(),
            AppScreen::OrganizeWorkspace(mode) => self
                .render_organize_workspace(mode, palette, cx)
                .into_any_element(),
            AppScreen::OptimizeWorkspace(mode) => self
                .render_optimize_workspace(mode, palette, cx)
                .into_any_element(),
            AppScreen::ConvertWorkspace(route) => self
                .render_convert_workspace(route, palette, cx)
                .into_any_element(),
            AppScreen::PhoneReceive => self.render_phone_receive(palette, cx).into_any_element(),
            AppScreen::Settings(cat) => self.render_settings(cat, palette, cx).into_any_element(),
        };

        let root = div()
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(content)
            .children(self.render_context_menu(window, palette, cx));

        match self.controller.settings.appearance.text_size {
            tss_settings::TextSize::FollowSystem | tss_settings::TextSize::Standard => {
                root.text_sm()
            }
            tss_settings::TextSize::Larger => root.text_base(),
            tss_settings::TextSize::ExtraLarge => root.text_lg(),
        }
    }
}
