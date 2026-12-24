mod art;
mod library;
use library::{LibraryTab, VisibleFiles};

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
    tab: LibraryTab,
    tabs: Vec<LibraryTab>,
    current_tab: usize,
    sidebar_collapsed: bool,
    sidebar_drawer: bool,
    columns: usize,
    visible: VisibleFiles,
    renderer: String,
    font_choices: Vec<String>,
    font_menu_open: bool,
    viewport_width: f32,
    pub(crate) search_focused: bool,
    pub(crate) reader_find_query: String,
    pub(crate) reader_find_index: usize,
    pub(crate) settings_search_query: String,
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
            tab: LibraryTab::new(view_mode),
            tabs: vec![LibraryTab::new(view_mode)],
            current_tab: 0,
            sidebar_collapsed: false,
            sidebar_drawer: false,
            columns: 1,
            visible: VisibleFiles::default(),
            renderer: String::new(),
            font_choices: vec![],
            font_menu_open: false,
            viewport_width: 1366.,
            search_focused: false,
            reader_find_query: String::new(),
            reader_find_index: 0,
            settings_search_query: String::new(),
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

    fn save_folder(&self, fallback: &Path) -> PathBuf {
        self.controller
            .settings
            .resolve_suggested_save_folder(&[], fallback)
    }

    pub(crate) fn save_settings(&self) {
        let _ = self.settings_store.save(&self.controller.settings);
    }

    pub(crate) fn reload_catalog_state(&mut self) {
        self.sources = self.catalog.list_sources().unwrap_or_default();
        self.visible = VisibleFiles::default();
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
        self.reader_preview_png = None;
        let pdf_path = r.readable_path.clone();
        let source = pdf_path.clone();
        let zoom = r.zoom_percent;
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
                if app.reader.as_ref().is_some_and(|cur| {
                    cur.current_page == page
                        && cur.readable_path == source
                        && cur.zoom_percent == zoom
                }) {
                    app.reader_preview_png = png;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn refresh_ocr_preview(&mut self, cx: &mut Context<Self>) {
        let pdf_path = self.ocr_session.as_ref().map(|s| s.snapshot_path.clone());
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
        self.ocr_preview_png = None;
        let source = pdf_path.clone();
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
                if app.ocr_selected_page == page
                    && app
                        .ocr_session
                        .as_ref()
                        .is_some_and(|s| s.snapshot_path == source)
                {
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

        if matches!(
            self.pending_confirmation,
            Some((_, _, ActionKind::OpenReader | ActionKind::Preview))
        ) {
            if key == "escape" {
                self.dismiss_dialog();
                cx.notify();
            }
            return;
        }
        match self.controller.screen {
            AppScreen::Library => {
                if event.keystroke.modifiers.control || event.keystroke.modifiers.platform {
                    match key {
                        "t" => self.new_tab(),
                        "w" => self.close_tab(self.current_tab),
                        "f" => self.search_focused = true,
                        _ => return,
                    }
                    cx.notify();
                    return;
                }
                if key == "escape" && self.sidebar_drawer {
                    self.sidebar_drawer = false;
                    cx.notify();
                    return;
                }
                if self.search_focused {
                    match key {
                        "backspace" => {
                            self.tab.query().pop();
                        }
                        "escape" | "enter" => {
                            self.search_focused = false;
                        }
                        _ => {
                            if let Some(s) = ch
                                && !event.keystroke.modifiers.control
                                && !event.keystroke.modifiers.platform
                            {
                                self.tab.query().push_str(s);
                            }
                        }
                    }
                    cx.notify();
                    return;
                }
                match key {
                    "down" | "up" => {
                        self.navigate_rows(key == "down");
                        cx.notify();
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
                        if !self.tab.query().is_empty() {
                            self.tab.query().clear();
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
                    self.font_menu_open = false;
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
        let job_id = self.begin_job();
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
                if app.active_check_id != job_id {
                    return;
                }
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
                    let job_id = app.begin_job();
                    app.busy_filename = Some(file_label(&folder));
                    app.status_message = Some(format!("⏳ Indexing {}...", folder.display()));
                    cx.notify();
                    (
                        job_id,
                        app.data_dir.join("catalog.sqlite"),
                        app.controller.discovery_options.clone(),
                        cx.background_executor().clone(),
                    )
                });
                if let Ok((job_id, db_path, opts, bg)) = params {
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
                        if app.active_check_id != job_id {
                            return;
                        }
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

        let check_id = self.begin_job();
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

        let rx = cx.prompt_for_new_path(
            &self.save_folder(&suggested_dir),
            Some("Merged-document.pdf"),
        );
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

    // A dismissed background task must never replace a newer result or clear its spinner.
    fn begin_job(&mut self) -> u64 {
        self.active_check_id = self.active_check_id.wrapping_add(1);
        self.is_busy = true;
        self.active_check_id
    }

    pub(crate) fn cancel_active_check(&mut self) {
        self.active_check_id = self.active_check_id.wrapping_add(1);
        self.is_busy = false;
        self.busy_filename = None;
        let message = Some("Cancelled".to_string());
        match self.controller.screen {
            AppScreen::OptimizeWorkspace(_) => self.optimize_result_summary = message,
            AppScreen::ConvertWorkspace(_) => self.convert_result_summary = message,
            _ => self.status_message = message,
        }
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
        let check_id = self.begin_job();
        let fname = file_label(path);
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
                .bg(p.bg)
                .text_color(p.text)
                .border_b_1().border_color(p.warning)
                .flex().flex_col()
                .gap_2()
                .child(div().flex().items_center().gap_2()
                    .child(art::icon(art::Icon::Alert,18.,p.warning))
                    .child(div().flex_1().min_w_0().truncate().child(names)))
                .child(self.controller.label(TextKey::SignedInputWarning))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .id("signed-confirm-btn")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .bg(p.accent)
                                .text_color(p.accent_text)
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
                                .child(self.controller.label(TextKey::CreateSeparateCopy)),
                        )
                        .child(
                            div()
                                .id("signed-cancel-btn")
                                .px_3()
                                .py_1()
                                .rounded_md()
                                .border_1()
                                .border_color(p.border)
                                .cursor_pointer()
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.pending_signed_confirmation = None;
                                    app.confirmed_signed_input = None;
                                    app.status_message =
                                        Some("Cancelled — signed original untouched.".to_string());
                                    cx.notify();
                                }))
                                .child(self.controller.label(TextKey::Cancel)),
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
        let label = match self.controller.screen {
            AppScreen::OptimizeWorkspace(_) => self.optimize_result_summary.as_deref(),
            AppScreen::ConvertWorkspace(_) => self.convert_result_summary.as_deref(),
            _ => self.status_message.as_deref(),
        }
        .unwrap_or(self.controller.label(TextKey::CheckChecking))
        .trim_start_matches("⏳ ")
        .to_string();
        Some(
            div()
                .w_full()
                .flex_none()
                .px_4()
                .py_2()
                .bg(p.selection)
                .text_color(p.text)
                .flex()
                .items_center()
                .gap_3()
                .child(art::spinner(p))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(
                    div()
                        .id("workspace-cancel-busy")
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(p.surface)
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.surface_hover))
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.cancel_active_check();
                            cx.notify();
                        }))
                        .child(self.controller.label(TextKey::Cancel)),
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
            .gap_5()
            .child(art::folder_art())
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("TSS PDF"),
            )
            .child(div().text_lg().text_color(p.text_muted).child(title))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .justify_center()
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
        self.viewport_width = width_px;
        let new_layout = LayoutMode::from_available_width(width_px.max(0.0) as u32);
        if new_layout != self.controller.layout {
            self.controller.resize_window(width_px.max(0.0) as u32);
        }

        let mut mode = self.controller.settings.appearance.theme;
        if mode == tss_settings::ThemeMode::System
            && matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            )
        {
            mode = tss_settings::ThemeMode::Dark;
        }
        if self.renderer.is_empty() {
            self.renderer = window
                .gpu_specs()
                .map(|gpu| {
                    format!(
                        "{} · {}",
                        gpu.device_name,
                        if gpu.is_software_emulated {
                            "Software"
                        } else {
                            "Hardware accelerated"
                        }
                    )
                })
                .unwrap_or_else(|| "Device information unavailable".into());
            if std::env::var_os("TSS_PDF_LOG_RENDERER").is_some() {
                eprintln!("TSS PDF renderer: {}", self.renderer);
            }
        }
        let palette = Palette::for_theme(mode);
        let content = match self.controller.screen {
            AppScreen::FirstLaunchLanguagePicker => {
                self.render_first_launch(palette, cx).into_any_element()
            }
            AppScreen::Library => self
                .render_library(width_px, palette, cx)
                .into_any_element(),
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

        let mut root = div()
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(content)
            .children(self.render_context_menu(window, palette, cx))
            .children(self.document_dialog(palette, cx));

        if let Some(name) = self.controller.settings.appearance.ui_font.clone() {
            root = root.font_family(name);
        }
        match self.controller.settings.appearance.text_size {
            tss_settings::TextSize::FollowSystem | tss_settings::TextSize::Standard => {
                root.text_sm()
            }
            tss_settings::TextSize::Larger => root.text_base(),
            tss_settings::TextSize::ExtraLarge => root.text_lg(),
        }
    }
}
