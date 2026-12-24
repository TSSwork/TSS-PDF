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
                                    .rounded_sm()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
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
                            .w(px(230.0))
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
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.surface)
                                    .text_xs()
                                    .child(if self.settings_search_query.is_empty() {
                                        "🔍 Type to search settings...".to_string()
                                    } else {
                                        format!("🔍 {}|", self.settings_search_query)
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
                                            .rounded_sm()
                                            .bg(p.surface_hover)
                                            .text_xs()
                                            .cursor_pointer()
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
        let mut content = div()
            .id("settings-page-scroll")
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
                    .child(div().font_weight(gpui::FontWeight::BOLD).child("Text size"))
                    .child(
                        div().flex().gap_2().children(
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
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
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
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("List density"),
                    )
                    .child(
                        div().flex().gap_2().children(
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
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(if sel { p.accent } else { p.surface })
                                    .text_color(if sel { p.accent_text } else { p.text })
                                    .cursor_pointer()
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
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child("Live sample: Annual report.pdf · වාර්තාව.pdf · அறிக்கை.pdf"),
                    );
            }
            SettingsCategory::Library => {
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
                            .font_weight(gpui::FontWeight::BOLD)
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
                                .rounded_sm()
                                .border_1()
                                .border_color(if enabled { p.accent } else { p.border })
                                .bg(if enabled { p.accent } else { p.surface })
                                .text_color(if enabled { p.accent_text } else { p.text })
                                .cursor_pointer()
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
                            .rounded_sm()
                            .border_1()
                            .border_color(p.accent)
                            .bg(p.surface)
                            .cursor_pointer()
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
                            .font_weight(gpui::FontWeight::BOLD)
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
                            .rounded_md()
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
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
                            .font_weight(gpui::FontWeight::BOLD)
                            .child("Offline OCR Language Packs"),
                    )
                    .children(["eng", "sin", "tam"].iter().enumerate().map(|(i, code)| {
                        let code_owned = (*code).to_string();
                        let is_installed = installed.iter().any(|p| p == code);
                        div()
                            .px_3()
                            .py_2()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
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
                                    .rounded_sm()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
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
                            .font_weight(gpui::FontWeight::BOLD)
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
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Offline Engines Status"))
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
