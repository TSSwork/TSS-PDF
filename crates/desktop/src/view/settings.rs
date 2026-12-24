use super::{art::Icon, library::button};

fn section(label: &'static str) -> gpui::Div {
    div()
        .text_lg()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(label)
}

fn toggle(
    id: &'static str,
    label: &'static str,
    on: bool,
    p: Palette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .bg(p.surface)
        .p_3()
        .rounded(px(14.))
        .cursor_pointer()
        .child(div().flex_1().child(label))
        .child(
            div()
                .flex_none()
                .w(px(40.))
                .h(px(24.))
                .p(px(3.))
                .rounded_full()
                .bg(if on { p.accent } else { p.text_muted })
                .child(
                    div()
                        .ml(px(if on { 16. } else { 0. }))
                        .size(px(18.))
                        .rounded_full()
                        .bg(p.accent_text)
                        .shadow_sm(),
                ),
        )
}

use super::TssDesktopApp;
use crate::theme::Palette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use tss_checks::definitions::import_clamav_definition;
use tss_core::DocumentFormat;
use tss_i18n::{Language, TextKey, t};
use tss_settings::{ListDensity, SettingsCategory, TextSize, ThemeMode, search_settings};
use tss_ui::AppScreen;

impl TssDesktopApp {
    pub(crate) fn render_settings(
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
                    .flex_none()
                    .min_h(px(54.))
                    .py_2()
                    .flex_wrap()
                    .gap_2()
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
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.font_menu_open = false;
                                app.controller.screen = AppScreen::Library;
                                cx.notify();
                            }))
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(super::art::icon(super::art::Icon::Left, 16., p.text_muted))
                            .child(t(lang, TextKey::BackToLibrary)),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(t(lang, TextKey::Settings)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("settings-reset-page")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let prev =
                                            app.controller.settings.restore_page_defaults(category);
                                        app.undo_settings = Some(prev);
                                        app.controller.discovery_options.enabled_formats =
                                            app.controller.settings.discovered_formats.clone();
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
                                    .rounded(px(9.))
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(prev) = app.undo_settings.take() {
                                            app.controller.settings = prev;
                                            app.controller.discovery_options.enabled_formats =
                                                app.controller.settings.discovered_formats.clone();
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
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(
                        div()
                            .id("settings-sidebar-scroll")
                            .w(px(if self.viewport_width < 720. {
                                166.
                            } else {
                                226.
                            }))
                            .flex_none()
                            .h_full()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p_2()
                            .border_r_1()
                            .border_color(p.border)
                            .bg(p.sidebar_bg)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .px_2()
                                    .py_1()
                                    .mb_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.surface)
                                    .text_xs()
                                    .child(if self.settings_search_query.is_empty() {
                                        "Search settings".to_string()
                                    } else {
                                        format!("{}|", self.settings_search_query)
                                    }),
                            )
                            .children(
                                search_settings(&self.settings_search_query, lang)
                                    .into_iter()
                                    .enumerate()
                                    .map(|(i, hit)| {
                                        let target_cat = hit.category;
                                        div()
                                            .id(SharedString::from(format!("set-hit-{i}")))
                                            .px_2()
                                            .py_1()
                                            .rounded(px(9.))
                                            .bg(p.surface_hover)
                                            .text_xs()
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                app.controller.screen =
                                                    AppScreen::Settings(target_cat);
                                                cx.notify();
                                            }))
                                            .child(format!(
                                                "→ {} ({})",
                                                hit.label, hit.category_label
                                            ))
                                    }),
                            )
                            .children(categories.iter().enumerate().map(|(i, (cat, key))| {
                                let cat = *cat;
                                let selected = cat == category;
                                div()
                                    .id(SharedString::from(format!("set-cat-{i}")))
                                    .px_3()
                                    .py_2()
                                    .rounded(px(9.))
                                    .bg(if selected { p.selection } else { p.sidebar_bg })
                                    .text_color(if selected { p.accent } else { p.text })
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.screen = AppScreen::Settings(cat);
                                        cx.notify();
                                    }))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(super::art::icon(
                                        [
                                            super::art::Icon::Settings,
                                            super::art::Icon::Library,
                                            super::art::Icon::Organize,
                                            super::art::Icon::Shield,
                                            super::art::Icon::Scan,
                                            super::art::Icon::Phone,
                                            super::art::Icon::Sort,
                                            super::art::Icon::File,
                                        ][i],
                                        17.,
                                        p.accent,
                                    ))
                                    .child(div().flex_1().min_w_0().child(t(lang, *key)))
                            })),
                    )
                    .child(self.render_settings_page(category, p, cx)),
            )
    }

    fn font_picker(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let font = self
            .controller
            .settings
            .appearance
            .ui_font
            .as_deref()
            .unwrap_or("System font");
        div()
            .flex_none()
            .child(
                button(
                    "fonts",
                    Icon::Settings,
                    format!("Interface font · {font}"),
                    p,
                    false,
                )
                .justify_start()
                .bg(p.surface)
                .on_click(cx.listener(|app, _, _, cx| {
                    if app.font_choices.is_empty() {
                        app.font_choices = cx.text_system().all_font_names();
                        app.font_choices
                            .sort_by_cached_key(|name| name.to_lowercase());
                        app.font_choices.dedup();
                    }
                    app.font_menu_open = !app.font_menu_open;
                    cx.notify();
                })),
            )
            .children(self.font_menu_open.then(|| {
                let rows = self.font_choices.len() + 1;
                gpui::uniform_list(
                    "font-picker",
                    rows,
                    cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|i| {
                                let family = i
                                    .checked_sub(1)
                                    .and_then(|n| app.font_choices.get(n))
                                    .cloned();
                                div()
                                    .id(("font-choice", i))
                                    .h(px(32.))
                                    .px_3()
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .hover(move |s| s.bg(p.selection))
                                    .child(family.clone().unwrap_or_else(|| "System font".into()))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.settings.appearance.ui_font = family.clone();
                                        app.font_menu_open = false;
                                        app.save_settings();
                                        cx.notify();
                                    }))
                            })
                            .collect()
                    }),
                )
                .h(px(164.))
                .w_full()
                .bg(p.surface)
            }))
    }

    fn render_settings_page(
        &self,
        category: SettingsCategory,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let mut content = div()
            .id("settings-page-scroll")
            .min_w_0()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_6()
            .flex()
            .flex_col()
            .gap_4();
        match category {
            SettingsCategory::GeneralAppearance => {
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("App Language"),
                    )
                    .child(div().flex().flex_wrap().gap_2().children(
                        Language::ALL.iter().copied().map(|l| {
                            let sel = self.controller.settings.language == l;
                            div()
                                .id(SharedString::from(format!("set-lang-{}", l.code())))
                                .px_4()
                                .py_2()
                                .rounded(px(10.))
                                .border_1()
                                .border_color(p.border)
                                .bg(if sel { p.accent } else { p.surface })
                                .text_color(if sel { p.accent_text } else { p.text })
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.8))
                                .active(|s| s.opacity(0.62))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.controller.settings.language = l;
                                    app.save_settings();
                                    cx.notify();
                                }))
                                .child(l.native_name())
                        }),
                    ))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Theme"))
                    .child(
                        div().flex().flex_wrap().gap_2().children(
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
                                    .rounded(px(10.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.settings.appearance.theme = mode;
                                        app.save_settings();
                                        cx.notify();
                                    }))
                                    .child(*lbl)
                            }),
                        ),
                    )
                    .child(self.font_picker(p, cx))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Text size"),
                    )
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                (TextSize::FollowSystem, "Follow system"),
                                (TextSize::Standard, "Standard"),
                                (TextSize::Larger, "Larger"),
                                (TextSize::ExtraLarge, "Extra Large"),
                            ]
                            .iter()
                            .enumerate()
                            .map(|(i, (sz, lbl))| {
                                let sz = *sz;
                                let sel = self.controller.settings.appearance.text_size == sz;
                                div()
                                    .id(SharedString::from(format!("txtsz-{i}")))
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.settings.appearance.text_size = sz;
                                        app.save_settings();
                                        cx.notify();
                                    }))
                                    .child(*lbl)
                            }),
                        ),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("List density"),
                    )
                    .child(
                        div().flex().flex_wrap().gap_2().children(
                            [
                                (ListDensity::Compact, "Compact"),
                                (ListDensity::Standard, "Standard"),
                                (ListDensity::Comfortable, "Comfortable"),
                            ]
                            .iter()
                            .enumerate()
                            .map(|(i, (dens, lbl))| {
                                let dens = *dens;
                                let sel = self.controller.settings.appearance.list_density == dens;
                                div()
                                    .id(SharedString::from(format!("dens-{i}")))
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.controller.settings.appearance.list_density = dens;
                                        app.save_settings();
                                        cx.notify();
                                    }))
                                    .child(*lbl)
                            }),
                        ),
                    )
                    .child(
                        div()
                            .p_3()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child("Live sample: Annual report.pdf · වාර්තාව.pdf · அறிக்கை.pdf"),
                    );
            }
            SettingsCategory::Library => {
                content = content.child(
                    toggle(
                        "auto-inspector",
                        "Open Details in wide windows",
                        self.controller.settings.show_details_pane,
                        p,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        let show = &mut app.controller.settings.show_details_pane;
                        *show = !*show;
                        app.controller.details_drawer_open = *show && app.viewport_width >= 1200.;
                        app.save_settings();
                        cx.notify();
                    })),
                );
                let all_formats = [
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
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Discovered file types"),
                    )
                    .child(div().flex().flex_wrap().gap_2().children(
                        all_formats.iter().enumerate().map(|(i, fmt)| {
                            let fmt = *fmt;
                            let enabled =
                                self.controller.settings.discovered_formats.contains(&fmt);
                            div()
                                .id(SharedString::from(format!("disc-fmt-{i}")))
                                .px_3()
                                .py_1()
                                .rounded(px(9.))
                                .border_1()
                                .border_color(if enabled { p.accent } else { p.border })
                                .bg(if enabled { p.accent } else { p.surface })
                                .text_color(if enabled { p.accent_text } else { p.text })
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.8))
                                .active(|s| s.opacity(0.62))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if !app.controller.settings.discovered_formats.remove(&fmt) {
                                        app.controller.settings.discovered_formats.insert(fmt);
                                    }
                                    app.controller.discovery_options.enabled_formats =
                                        app.controller.settings.discovered_formats.clone();
                                    app.save_settings();
                                    app.rescan_all_locations_async(cx);
                                }))
                                .child(fmt.display_name())
                        }),
                    ))
                    .child(
                        div()
                            .id("disc-fmt-enable-all")
                            .px_3()
                            .py_1()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.accent)
                            .bg(p.surface)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.enable_all_discovered_formats(cx);
                            }))
                            .child("Enable all Office, JPG & HTML types and rescan Library"),
                    );
            }
            SettingsCategory::DocumentChecks => {
                let ready = self.cached_engines.clamav_ready;
                let user_db = self.data_dir.join("clamav");
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Scanner status"),
                    )
                    .child(format!(
                        "Status: {} · Engine: {} · Definitions: {}",
                        if ready {
                            "Ready"
                        } else {
                            "Definitions missing"
                        },
                        self.cached_engines.clamav_engine_version,
                        self.cached_engines.clamav_defs_version
                    ))
                    .child(
                        div()
                            .id("import-clamav-usb")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let db_dir = user_db.clone();
                                let rx = cx.prompt_for_paths(PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some(
                                        "Select ClamAV definition file (.cvd or .cld)".into(),
                                    ),
                                });
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(paths))) = rx.await
                                        && let Some(file) = paths.into_iter().next()
                                    {
                                        let _ = this.update(cx, |app, cx| {
                                            match import_clamav_definition(&file, &db_dir) {
                                                Ok(res) => {
                                                    app.status_message = Some(format!(
                                                        "Imported ClamAV definitions: {}",
                                                        res.header_summary
                                                    ));
                                                    app.refresh_engine_status_async(cx);
                                                }
                                                Err(e) => {
                                                    app.status_message = Some(format!(
                                                        "Definition import failed: {e}"
                                                    ));
                                                }
                                            }
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                                let _ = app;
                            }))
                            .child("Import definition update (.cvd / .cld)"),
                    )
                    .children(
                        self.status_message
                            .clone()
                            .map(|m| div().text_sm().child(m)),
                    );
            }
            SettingsCategory::OcrLanguages => {
                let installed = &self.cached_engines.installed_ocr_packs;
                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Offline OCR Language Packs"),
                    )
                    .children(["eng", "sin", "tam"].iter().enumerate().map(|(i, code)| {
                        let code_owned = (*code).to_string();
                        let is_installed = installed.iter().any(|p| p == code);
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(format!(
                                "{code}.traineddata — {}",
                                if is_installed {
                                    "Installed"
                                } else {
                                    "Not installed"
                                }
                            ))
                            .child(
                                div()
                                    .id(SharedString::from(format!("import-ocr-{i}")))
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let lang_code = code_owned.clone();
                                        let rx = cx.prompt_for_paths(PathPromptOptions {
                                            files: true,
                                            directories: false,
                                            multiple: false,
                                            prompt: Some(
                                                format!("Select {lang_code}.traineddata").into(),
                                            ),
                                        });
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(paths))) = rx.await
                                                && let Some(file) = paths.into_iter().next()
                                            {
                                                let _ = this.update(cx, |app, cx| {
                                                    match app
                                                        .pack_manager()
                                                        .import_pack(&lang_code, &file)
                                                    {
                                                        Ok(_) => {
                                                            app.status_message = Some(format!(
                                                                "Installed {lang_code} OCR pack."
                                                            ));
                                                            app.refresh_engine_status_async(cx);
                                                        }
                                                        Err(e) => {
                                                            app.status_message = Some(format!(
                                                                "OCR pack import failed: {e}"
                                                            ));
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                        let _ = app;
                                    }))
                                    .child("Import local pack"),
                            )
                    }))
                    .children(
                        self.status_message
                            .clone()
                            .map(|m| div().text_sm().child(m)),
                    );
            }
            SettingsCategory::AboutUpdates => {
                let qpdf_ok = self.cached_engines.qpdf_available;
                let tess_ok = self.cached_engines.tesseract_available;
                let lo_ok = self.cached_engines.libreoffice_available;
                let clam_ok = self.cached_engines.clamav_ready;
                let packs = &self.cached_engines.installed_ocr_packs;

                content = content
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("TSS PDF v{}", env!("CARGO_PKG_VERSION"))),
                    )
                    .child(format!(
                        "Platform: {}-{}",
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ))
                    .child(
                        div()
                            .p_3()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Offline engines"))
                            .child(format!(
                                "PDF Engine: {} (pure-rust lopdf always available)",
                                if qpdf_ok { "qpdf + lopdf" } else { "lopdf" }
                            ))
                            .child(format!(
                                "ClamAV Definitions: {}",
                                if clam_ok { "Ready" } else { "Missing" }
                            ))
                            .child(format!(
                                "Tesseract OCR: {} · Installed packs: {:?}",
                                if tess_ok { "Available" } else { "Not installed" },
                                packs
                            ))
                            .child(format!(
                                "LibreOffice (Office → PDF): {}",
                                if lo_ok { "Available" } else { "Not installed" }
                            )),
                    )
                    .child(
                        "Offline updates: Download the verified release kit on an internet-connected computer, verify its signature and SHA-256 checksum, transfer via approved USB media, quit TSS PDF, and replace/install. User catalog, tags, preferences, ClamAV definitions, and OCR packs are preserved.",
                    );
            }
            SettingsCategory::ToolsSaving => {
                let folder = self.controller.settings.fixed_save_folder.as_ref();
                content = content
                    .child(section(t(lang, TextKey::SettingsToolsSaving)))
                    .child("Suggested folder for Save As")
                    .child(
                        div().p_3().rounded(px(14.)).bg(p.surface).child(
                            folder
                                .map(|path| path.display().to_string())
                                .unwrap_or_else(|| "Source folder".into()),
                        ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                button("choose-folder", Icon::Folder, "Choose folder", p, true)
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        let picker = cx.prompt_for_paths(PathPromptOptions {
                                            files: false,
                                            directories: true,
                                            multiple: false,
                                            prompt: None,
                                        });
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(paths))) = picker.await
                                                && let Some(path) = paths.into_iter().next()
                                            {
                                                let _ = this.update(cx, |app, cx| {
                                                    app.controller.settings.fixed_save_folder =
                                                        Some(path);
                                                    app.save_settings();
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    })),
                            )
                            .child(
                                button("reset-folder", Icon::Close, "Use source folder", p, false)
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.controller.settings.fixed_save_folder = None;
                                        app.save_settings();
                                        cx.notify();
                                    })),
                            ),
                    );
            }
            SettingsCategory::ReceivePhone => {
                content = content
                    .child(section(t(lang, TextKey::SettingsReceivePhone)))
                    .child(
                        toggle(
                            "phone-visible",
                            "Show Receive from phone in the Library",
                            self.controller.settings.show_receive_from_phone,
                            p,
                        )
                        .on_click(cx.listener(|app, _, _, cx| {
                            let visible = &mut app.controller.settings.show_receive_from_phone;
                            *visible = !*visible;
                            app.save_settings();
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .text_color(p.text_muted)
                            .child(t(lang, TextKey::PhoneUseCableOrLocalImport)),
                    );
            }
            SettingsCategory::PerformanceStorage => {
                content = content
                    .child(section(t(lang, TextKey::SettingsPerformanceStorage)))
                    .child(
                        div()
                            .p_4()
                            .rounded(px(14.))
                            .bg(p.surface)
                            .child("Graphics renderer")
                            .child(
                                div()
                                    .mt_1()
                                    .text_color(p.text_muted)
                                    .child(self.renderer.clone()),
                            ),
                    )
                    .child(
                        div()
                            .p_4()
                            .rounded(px(14.))
                            .bg(p.surface)
                            .child(format!(
                                "{} · {}      {} · {}",
                                t(lang, TextKey::AllFiles),
                                self.controller.documents.len(),
                                t(lang, TextKey::Locations),
                                self.sources.len()
                            ))
                            .child(
                                div()
                                    .mt_1()
                                    .text_color(p.text_muted)
                                    .child(self.data_dir.display().to_string()),
                            ),
                    )
                    .child(
                        button("rescan", Icon::Folder, "Refresh library", p, false)
                            .justify_start()
                            .on_click(
                                cx.listener(|app, _, _, cx| app.rescan_all_locations_async(cx)),
                            ),
                    )
                    .children(
                        self.status_message
                            .clone()
                            .map(|msg| div().text_sm().child(msg)),
                    );
            }
        }
        content
    }
}
