use crate::theme::Palette;
use directories::ProjectDirs;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use std::path::{Path, PathBuf};
use tss_catalog::{Catalog, DocumentRecord, SourceRecord};
use tss_checks::{ClamScanAdapter, DocumentChecker, OneTimeConfirmation};
use tss_core::{ActionKind, CheckStatus, DocumentFormat, TempJobStore};
use tss_engines::{DefaultPdfEngine, QpdfEngine};
use tss_i18n::{Language, TextKey, t};
use tss_settings::{
    LibraryViewMode, ListDensity, Settings, SettingsCategory, SettingsStore, TextSize, ThemeMode,
};
use tss_ui::{AppController, AppScreen, LayoutMode};
use tss_workflows::WorkflowError;
use tss_workflows::reader::{PrintScope, ReaderSession};

const SIX_TAGS: [(&str, u32); 6] = [
    ("Urgent", 0xd1242f),
    ("For review", 0xbf8700),
    ("Circular", 0x0969da),
    ("Finance", 0x1a7f37),
    ("Signed", 0x8250df),
    ("Archive", 0x6e7781),
];

pub struct TssDesktopApp {
    controller: AppController,
    catalog: Catalog,
    settings_store: SettingsStore,
    temp_store: TempJobStore,
    sources: Vec<SourceRecord>,
    active_source_filter: Option<PathBuf>,
    active_format_filter: Option<DocumentFormat>,
    active_tag_filter: Option<String>,
    view_mode: LibraryViewMode,
    status_message: Option<String>,
    pending_confirmation: Option<(PathBuf, String, ActionKind)>,
    reader: Option<ReaderSession>,
    undo_settings: Option<Settings>,
}

impl TssDesktopApp {
    pub fn new(_cx: &mut Context<Self>) -> Self {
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

        let mut controller = AppController::from_settings(settings, 1366);
        controller.documents = documents;

        Self {
            controller,
            catalog,
            settings_store,
            temp_store,
            sources,
            active_source_filter: None,
            active_format_filter: None,
            active_tag_filter: None,
            view_mode,
            status_message: None,
            pending_confirmation: None,
            reader: None,
            undo_settings: None,
        }
    }

    fn save_settings(&self) {
        let _ = self.settings_store.save(&self.controller.settings);
    }

    fn reload_catalog_state(&mut self) {
        self.sources = self.catalog.list_sources().unwrap_or_default();
        self.controller.documents = self.catalog.list_documents().unwrap_or_default();
    }

    fn filtered_documents(&self) -> Vec<DocumentRecord> {
        self.controller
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
                true
            })
            .cloned()
            .collect()
    }

    fn prompt_add_location(&mut self, cx: &mut Context<Self>) {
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
                let _ = this.update(cx, |app, cx| {
                    match app.controller.add_location(&mut app.catalog, &folder) {
                        Ok(()) => {
                            app.reload_catalog_state();
                            app.status_message =
                                Some(format!("Indexed folder: {}", folder.display()));
                        }
                        Err(e) => {
                            app.status_message = Some(format!("Could not add location: {e}"));
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn prompt_add_files_for_merge(&mut self, cx: &mut Context<Self>) {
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

    fn execute_merge(&mut self, confirmation: Option<OneTimeConfirmation>) {
        let scanner = ClamScanAdapter::system_default();
        let checker = DocumentChecker::new(scanner, self.temp_store.clone());
        let confs: Vec<OneTimeConfirmation> = confirmation.into_iter().collect();
        let qpdf = QpdfEngine::system_default();

        let res = if qpdf.is_available() {
            self.controller
                .run_merge(&mut self.catalog, &checker, &qpdf, &self.temp_store, &confs)
        } else {
            let engine = DefaultPdfEngine;
            self.controller.run_merge(
                &mut self.catalog,
                &checker,
                &engine,
                &self.temp_store,
                &confs,
            )
        };

        self.reload_catalog_state();
        match res {
            Ok(()) => {
                self.pending_confirmation = None;
                let pages = self
                    .controller
                    .prepared_merge
                    .as_ref()
                    .map(|p| p.page_count)
                    .unwrap_or(0);
                self.status_message = Some(format!(
                    "Merged copy ready ({pages} pages). Click Save As to save a separate file."
                ));
            }
            Err(WorkflowError::ConfirmationRequired { path, sha256, .. }) => {
                self.pending_confirmation = Some((path.clone(), sha256, ActionKind::MergePdfs));
                self.status_message = Some(format!(
                    "Check incomplete for {}. Confirm one-time override or cancel.",
                    path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                ));
            }
            Err(WorkflowError::ThreatBlocked { path, threat_name }) => {
                self.pending_confirmation = None;
                self.status_message = Some(format!(
                    "BLOCKED: Threat '{threat_name}' detected in {}. Remove this file or cancel.",
                    path.display()
                ));
            }
            Err(e) => {
                self.pending_confirmation = None;
                self.status_message = Some(format!("Merge failed: {e}"));
            }
        }
    }

    fn prompt_save_merge(&mut self, cx: &mut Context<Self>) {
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
                                let _ = app.controller.refresh_location(&mut app.catalog, parent);
                            }
                            app.reload_catalog_state();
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

    fn open_in_reader(&mut self, path: &Path, confirmation: Option<&OneTimeConfirmation>) {
        let scanner = ClamScanAdapter::system_default();
        let checker = DocumentChecker::new(scanner, self.temp_store.clone());
        let engine = DefaultPdfEngine;
        match ReaderSession::open(
            Some(&mut self.catalog),
            &checker,
            &engine,
            None,
            &self.temp_store,
            path,
            false,
            confirmation,
        ) {
            Ok(session) => {
                self.pending_confirmation = None;
                self.reader = Some(session);
                self.controller.screen = AppScreen::Reader;
                self.reload_catalog_state();
                self.status_message = None;
            }
            Err(WorkflowError::ConfirmationRequired { path, sha256, .. }) => {
                self.pending_confirmation = Some((path.clone(), sha256, ActionKind::OpenReader));
                self.status_message = Some(format!(
                    "Check incomplete for {}. Confirm Open anyway or Cancel.",
                    path.display()
                ));
                self.reload_catalog_state();
            }
            Err(WorkflowError::ThreatBlocked { path, threat_name }) => {
                self.pending_confirmation = None;
                self.status_message = Some(format!(
                    "BLOCKED: Threat '{threat_name}' detected in {}.",
                    path.display()
                ));
                self.reload_catalog_state();
            }
            Err(e) => {
                self.status_message = Some(format!("Could not open document: {e}"));
            }
        }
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
            .and_then(|s| s.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| t(lang, TextKey::AllFiles).to_string());

        // Top toolbar
        let toolbar = div()
            .h(px(44.0))
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(div().flex().items_center().gap_3().child(
                div().font_weight(gpui::FontWeight::SEMIBOLD).child(format!(
                    "{} / {}",
                    t(lang, TextKey::AppTitle),
                    scope_label
                )),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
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

        // Left sidebar
        let sidebar = div()
            .w(sidebar_w)
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .border_r_1()
            .border_color(p.border)
            .bg(p.sidebar_bg)
            .p_2()
            .child(
                div()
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
                            .mt_3()
                            .px_2()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(t(lang, TextKey::Locations)),
                    )
                    .children(self.sources.iter().enumerate().map(|(i, src)| {
                        let root = src.root_path.clone();
                        let label = src
                            .root_path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| src.root_path.display().to_string());
                        let prefix = if src.is_pin { "📌 " } else { "📁 " };
                        div()
                            .id(SharedString::from(format!("src-{i}")))
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.active_source_filter = Some(root.clone());
                                cx.notify();
                            }))
                            .child(format!("{prefix}{label}"))
                    }))
                    .child(
                        div()
                            .mt_3()
                            .px_2()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(t(lang, TextKey::FileTypes)),
                    )
                    .child(
                        div()
                            .id("fmt-pdf")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.active_format_filter = Some(DocumentFormat::Pdf);
                                cx.notify();
                            }))
                            .child("PDF"),
                    )
                    .child(
                        div()
                            .mt_3()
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

        // Center file area
        let center_header = div()
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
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
                            .id("tools-merge-btn")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                if app.controller.library.checked_files.len() >= 2 {
                                    if let Err(e) = app.controller.open_merge_from_checked() {
                                        app.status_message = Some(e);
                                    }
                                    cx.notify();
                                } else {
                                    app.prompt_add_files_for_merge(cx);
                                }
                            }))
                            .child(if total_checked >= 2 {
                                format!("{} ({total_checked})", t(lang, TextKey::MergePdfs))
                            } else {
                                format!(
                                    "{} ▸ {}",
                                    t(lang, TextKey::Tools),
                                    t(lang, TextKey::MergePdfs)
                                )
                            }),
                    ),
            );

        let file_rows = if docs.is_empty() {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .text_color(p.text_muted)
                .child("No documents indexed yet.")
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
        } else {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .p_2()
                .gap_1()
                .children(docs.iter().enumerate().map(|(i, doc)| {
                    let path = doc.path.clone();
                    let path_chk = doc.path.clone();
                    let is_active = self.controller.library.active_row.as_ref() == Some(&doc.path);
                    let is_checked = self.controller.library.checked_files.contains(&doc.path);
                    let (status_lbl, status_color) = check_badge(&doc.check_status, lang, p);

                    div()
                        .id(SharedString::from(format!("doc-row-{i}")))
                        .px_3()
                        .py_2()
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
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.controller.library.active_row = Some(path.clone());
                            cx.notify();
                        }))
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

        let center_pane = div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .child(center_header)
            .child(file_rows);

        // Right Details inspector
        let details_pane = if self.controller.details_drawer_open {
            let active_doc = self
                .controller
                .library
                .active_row
                .as_ref()
                .and_then(|active| self.controller.documents.iter().find(|d| &d.path == active));

            let mut panel = div()
                .w(px(300.0))
                .h_full()
                .border_l_1()
                .border_color(p.border)
                .bg(p.surface)
                .p_3()
                .flex()
                .flex_col()
                .gap_3()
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
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(doc.path.display().to_string()),
                    )
                    .child(div().text_xs().text_color(status_color).child(status_lbl))
                    .child(
                        div()
                            .id("details-open-reader")
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.open_in_reader(&open_path, None);
                                cx.notify();
                            }))
                            .child(format!(
                                "{} / {}",
                                t(lang, TextKey::Preview),
                                t(lang, TextKey::Open)
                            )),
                    );
            } else {
                panel = panel.child(
                    div()
                        .text_sm()
                        .text_color(p.text_muted)
                        .child("Select a file to see details and eligible tools."),
                );
            }

            // Show one-time override button if reader check was incomplete.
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
                            app.open_in_reader(&path, Some(&conf));
                            cx.notify();
                        }))
                        .child(t(lang, TextKey::OpenAnyway)),
                );
            }
            Some(panel)
        } else {
            None
        };

        // Status bar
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

    fn render_merge_workspace(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let sources = self
            .controller
            .merge_session
            .as_ref()
            .map(|s| s.ordered_sources.clone())
            .unwrap_or_default();
        let has_prepared = self.controller.prepared_merge.is_some();

        let header = div()
            .h(px(48.0))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                div()
                    .id("merge-back-to-library")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.controller.back_to_library();
                        app.pending_confirmation = None;
                        cx.notify();
                    }))
                    .child(format!("‹ {}", t(lang, TextKey::BackToLibrary))),
            )
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(t(lang, TextKey::MergePdfs)),
            )
            .child(
                div()
                    .id("merge-add-more")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.prompt_add_files_for_merge(cx);
                    }))
                    .child(t(lang, TextKey::AddFiles)),
            );

        let cards = div()
            .flex_1()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .children(sources.iter().enumerate().map(|(i, path)| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                div()
                    .px_4()
                    .py_3()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().child(format!("{}. {}", i + 1, name)))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id(SharedString::from(format!("move-up-{i}")))
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.reorder_merge_move_earlier(i);
                                        cx.notify();
                                    }))
                                    .child("↑ Move earlier"),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("move-down-{i}")))
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some(s) = app.controller.merge_session.as_mut() {
                                            s.move_later(i);
                                        }
                                        cx.notify();
                                    }))
                                    .child("↓ Move later"),
                            ),
                    )
            }))
            .children(self.status_message.clone().map(|msg| {
                div()
                    .mt_3()
                    .p_3()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(msg)
            }))
            .children(self.pending_confirmation.clone().and_then(|(_, sha, act)| {
                if act == ActionKind::MergePdfs {
                    Some(
                        div()
                            .id("confirm-merge-override")
                            .mt_2()
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(p.warning)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.execute_merge(Some(OneTimeConfirmation {
                                    file_sha256: sha.clone(),
                                    action: ActionKind::MergePdfs,
                                }));
                                cx.notify();
                            }))
                            .child("Continue to Merge PDFs anyway (one-time)"),
                    )
                } else {
                    None
                }
            }));

        let footer = div()
            .h(px(56.0))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                div()
                    .text_sm()
                    .text_color(p.text_muted)
                    .child(format!("{} PDFs selected", sources.len())),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id("run-merge-action")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.execute_merge(None);
                                cx.notify();
                            }))
                            .child(format!(
                                "{} ({})",
                                t(lang, TextKey::MergePdfs),
                                sources.len()
                            )),
                    )
                    .children(has_prepared.then(|| {
                        div()
                            .id("save-merge-as")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(p.success)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.prompt_save_merge(cx);
                            }))
                            .child(t(lang, TextKey::SaveAs))
                    })),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(header)
            .child(cards)
            .child(footer)
    }

    fn render_reader(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let (title, page, total, zoom, text, searchable) = match &self.reader {
            Some(r) => (
                r.original_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                r.current_page,
                r.page_count,
                r.zoom_percent,
                r.copy_page_text(r.current_page).unwrap_or("").to_string(),
                r.has_searchable_text(),
            ),
            None => (String::new(), 1, 1, 100, String::new(), true),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(
                div()
                    .h(px(48.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(
                        div()
                            .id("reader-back")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(r) = app.reader.take() {
                                    r.close();
                                }
                                app.controller.screen = AppScreen::Library;
                                cx.notify();
                            }))
                            .child(format!("‹ {}", t(lang, TextKey::BackToLibrary))),
                    )
                    .child(div().font_weight(gpui::FontWeight::BOLD).child(title))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("reader-prev")
                                    .px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut() {
                                            let prev = r.current_page.saturating_sub(1).max(1);
                                            r.go_to_page(prev);
                                        }
                                        cx.notify();
                                    }))
                                    .child("‹"),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .child(format!("{page} / {total} · {zoom}%")),
                            )
                            .child(
                                div()
                                    .id("reader-next")
                                    .px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut() {
                                            let next = (r.current_page + 1).min(r.page_count);
                                            r.go_to_page(next);
                                        }
                                        cx.notify();
                                    }))
                                    .child("›"),
                            )
                            .child(
                                div()
                                    .id("reader-print")
                                    .px_3()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_ref()
                                            && let Ok(plan) = r.plan_print(PrintScope::CurrentPage)
                                        {
                                            app.status_message = Some(format!(
                                                "Print job prepared: {} (pages {:?})",
                                                plan.source_name, plan.pages
                                            ));
                                        }
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::Print)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(if searchable {
                        div()
                            .p_4()
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child(text)
                    } else {
                        div()
                            .p_4()
                            .rounded_md()
                            .border_1()
                            .border_color(p.warning)
                            .bg(p.surface)
                            .child(t(lang, TextKey::NoSearchableTextRunOcr))
                    }),
            )
    }

    fn render_settings(
        &self,
        category: SettingsCategory,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let categories = [
            (
                SettingsCategory::GeneralAppearance,
                TextKey::SettingsGeneralAppearance,
            ),
            (SettingsCategory::Library, TextKey::SettingsLibrary),
            (SettingsCategory::ToolsSaving, TextKey::SettingsToolsSaving),
            (
                SettingsCategory::DocumentChecks,
                TextKey::SettingsDocumentChecks,
            ),
            (
                SettingsCategory::OcrLanguages,
                TextKey::SettingsOcrLanguages,
            ),
            (
                SettingsCategory::ReceivePhone,
                TextKey::SettingsReceivePhone,
            ),
            (
                SettingsCategory::PerformanceStorage,
                TextKey::SettingsPerformanceStorage,
            ),
            (
                SettingsCategory::AboutUpdates,
                TextKey::SettingsAboutUpdates,
            ),
        ];

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(
                div()
                    .h(px(48.0))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(
                        div()
                            .id("settings-back")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.controller.screen = AppScreen::Library;
                                cx.notify();
                            }))
                            .child(format!("‹ {}", t(lang, TextKey::BackToLibrary))),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(t(lang, TextKey::Settings)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("settings-reset-page")
                                    .px_3()
                                    .py_1()
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let prev =
                                            app.controller.settings.restore_page_defaults(category);
                                        app.undo_settings = Some(prev);
                                        app.save_settings();
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::RestorePageDefaults)),
                            )
                            .children(self.undo_settings.is_some().then(|| {
                                div()
                                    .id("settings-undo")
                                    .px_3()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(prev) = app.undo_settings.take() {
                                            app.controller.settings = prev;
                                            app.save_settings();
                                        }
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::Undo))
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .w(px(230.0))
                            .p_2()
                            .border_r_1()
                            .border_color(p.border)
                            .bg(p.sidebar_bg)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(categories.iter().enumerate().map(|(i, (cat, key))| {
                                let cat = *cat;
                                let selected = cat == category;
                                div()
                                    .id(SharedString::from(format!("set-cat-{i}")))
                                    .px_3()
                                    .py_2()
                                    .rounded_sm()
                                    .bg(if selected { p.accent } else { p.sidebar_bg })
                                    .text_color(if selected { p.accent_text } else { p.text })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.screen = AppScreen::Settings(cat);
                                        cx.notify();
                                    }))
                                    .child(t(lang, *key))
                            })),
                    )
                    .child(self.render_settings_page(category, p, cx)),
            )
    }

    fn render_settings_page(
        &self,
        category: SettingsCategory,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut content = div().flex_1().p_6().flex().flex_col().gap_4();
        match category {
            SettingsCategory::GeneralAppearance => {
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("App Language"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .children(Language::ALL.iter().copied().map(|l| {
                                let sel = self.controller.settings.language == l;
                                div()
                                    .id(SharedString::from(format!("set-lang-{}", l.code())))
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.settings.language = l;
                                        app.save_settings();
                                        cx.notify();
                                    }))
                                    .child(l.native_name())
                            })),
                    )
                    .child(div().font_weight(gpui::FontWeight::BOLD).child("Theme"))
                    .child(
                        div().flex().gap_2().children(
                            [
                                (ThemeMode::System, "System"),
                                (ThemeMode::Light, "Light"),
                                (ThemeMode::Dark, "Dark"),
                            ]
                            .iter()
                            .enumerate()
                            .map(|(i, (mode, lbl))| {
                                let mode = *mode;
                                let sel = self.controller.settings.appearance.theme == mode;
                                div()
                                    .id(SharedString::from(format!("theme-{i}")))
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.settings.appearance.theme = mode;
                                        app.save_settings();
                                        cx.notify();
                                    }))
                                    .child(*lbl)
                            }),
                        ),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Text size & List density"),
                    )
                    .child(div().flex().gap_2().child(format!(
                        "Text size: {:?} · Density: {:?}",
                        self.controller.settings.appearance.text_size,
                        self.controller.settings.appearance.list_density
                    )))
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child("Live sample: Annual report.pdf · වාර්තාව.pdf · அறிக்கை.pdf"),
                    );
                let _ = (TextSize::Standard, ListDensity::Standard);
            }
            SettingsCategory::AboutUpdates => {
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(format!("TSS PDF v{}", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(format!(
                        "Platform: {}-{}",
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ))
                    .child(
                        "Offline updates: Download the verified release kit on an internet-connected computer, verify its signature and SHA-256 checksum, transfer via approved USB media, quit TSS PDF, and replace/install. User catalog, tags, preferences, ClamAV definitions, and OCR packs are preserved.",
                    );
            }
            other => {
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(format!("{other:?}")),
                    )
                    .child("Offline settings are stored locally per operating-system user.");
            }
        }
        content
    }
}

fn check_badge(status: &CheckStatus, lang: Language, p: Palette) -> (&'static str, gpui::Rgba) {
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
        match self.controller.screen {
            AppScreen::FirstLaunchLanguagePicker => {
                self.render_first_launch(palette, cx).into_any_element()
            }
            AppScreen::Library => self.render_library(palette, cx).into_any_element(),
            AppScreen::MergeWorkspace => {
                self.render_merge_workspace(palette, cx).into_any_element()
            }
            AppScreen::Reader => self.render_reader(palette, cx).into_any_element(),
            AppScreen::Settings(cat) => self.render_settings(cat, palette, cx).into_any_element(),
            AppScreen::OcrWorkspace | AppScreen::ExcelToPdfWorkspace => {
                self.render_library(palette, cx).into_any_element()
            }
        }
    }
}
