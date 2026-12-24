use super::{TssDesktopApp, file_label};
use crate::theme::Palette;
use gpui::{
    ClipboardItem, Context, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    PathPromptOptions, SharedString, StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};
use std::path::{Path, PathBuf};
use tss_checks::DocumentChecker;
use tss_engines::DefaultPdfEngine;
use tss_engines::ocr::TesseractAdapter;
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OptimizeMode};
use tss_workflows::ocr::{OcrSession, PageOcrState};
use tss_workflows::optimize::{CompressOutcome, RepairOutcome, run_compress_pdf, run_repair_pdf};

impl TssDesktopApp {
    pub(super) fn set_optimize_source(&mut self, path: Option<PathBuf>) {
        if self.is_busy && matches!(self.controller.screen, AppScreen::OptimizeWorkspace(_)) {
            self.cancel_active_check();
        }
        self.optimize_source = path;
        self.optimize_result_summary = None;
        self.ocr_session = None;
        self.ocr_selected_page = 1;
        self.ocr_compact_show_result = false;
        self.ocr_preview_png = None;
        if let Some(dir) = self.ocr_preview_dir.take() {
            dir.cleanup();
        }
        if let Some(output) = self.prepared_single.take() {
            output.discard();
        }
    }

    fn prompt_pick_optimize_pdf(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose a PDF".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    app.set_optimize_source(Some(path));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn execute_compress(&mut self, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(src) = self.optimize_source.clone() else {
            self.optimize_result_summary = Some("Choose a PDF first.".to_string());
            return;
        };
        let label = file_label(&src);
        let job_id = self.begin_job();
        self.busy_filename = Some(label.clone());
        self.optimize_result_summary = Some(format!(
            "⏳ Checking & compressing {label} in background..."
        ));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let outcome = bg
                .spawn(async move {
                    let mut cat = tss_catalog::Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let engine = DefaultPdfEngine;
                    run_compress_pdf(
                        cat.as_mut(),
                        &checker,
                        &engine,
                        &temp_store,
                        &src,
                        None,
                        None,
                    )
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != job_id {
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                match outcome {
                    Ok(CompressOutcome::SmallerCopyReady {
                        output,
                        original_bytes,
                        compressed_bytes,
                    }) => {
                        let saved_pct = 100.0
                            * (1.0 - (compressed_bytes as f64 / original_bytes.max(1) as f64));
                        app.prepared_single = Some(output);
                        app.optimize_result_summary = Some(format!(
                            "Smaller copy ready: {} KB → {} KB ({saved_pct:.1}% smaller). Click Save As.",
                            original_bytes.div_ceil(1024),
                            compressed_bytes.div_ceil(1024)
                        ));
                    }
                    Ok(CompressOutcome::NoReductionAchieved {
                        original_bytes,
                        candidate_bytes,
                    }) => {
                        app.prepared_single = None;
                        app.optimize_result_summary = Some(format!(
                            "No reduction achieved (original {} KB, candidate {} KB). Original kept.",
                            original_bytes.div_ceil(1024),
                            candidate_bytes.div_ceil(1024)
                        ));
                    }
                    Err(e) => app.optimize_result_summary = Some(format!("Couldn't compress: {e}")),
                }
                app.reload_catalog_state();
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_repair(&mut self, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(src) = self.optimize_source.clone() else {
            self.optimize_result_summary = Some("Choose a PDF first.".to_string());
            return;
        };
        let label = file_label(&src);
        let job_id = self.begin_job();
        self.busy_filename = Some(label.clone());
        self.optimize_result_summary =
            Some(format!("⏳ Checking & repairing {label} in background..."));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let outcome = bg
                .spawn(async move {
                    let mut cat = tss_catalog::Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let engine = DefaultPdfEngine;
                    run_repair_pdf(cat.as_mut(), &checker, &engine, &temp_store, &src, None)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != job_id {
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                match outcome {
                    Ok(RepairOutcome::NoRepairNeeded { page_count }) => {
                        app.prepared_single = None;
                        app.optimize_result_summary =
                            Some(format!("No repair needed ({page_count} readable pages)."));
                    }
                    Ok(RepairOutcome::RecoveredCopyReady { output }) => {
                        let pages = output.page_count;
                        app.prepared_single = Some(output);
                        app.optimize_result_summary = Some(format!(
                            "Recovered copy ready ({pages} pages). Click Save As."
                        ));
                    }
                    Ok(RepairOutcome::RecoveredWithWarnings { output, warnings }) => {
                        let pages = output.page_count;
                        app.prepared_single = Some(output);
                        app.optimize_result_summary = Some(format!(
                            "Recovered with warnings ({pages} pages readable): {}",
                            warnings.join("; ")
                        ));
                    }
                    Ok(RepairOutcome::CouldNotRecover { reason }) => {
                        app.prepared_single = None;
                        app.optimize_result_summary = Some(format!("Couldn't recover: {reason}"));
                    }
                    Err(e) => app.optimize_result_summary = Some(format!("Repair failed: {e}")),
                }
                app.reload_catalog_state();
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_ocr(&mut self, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(src) = self.optimize_source.clone() else {
            self.optimize_result_summary = Some("Choose a PDF first.".to_string());
            return;
        };
        let langs: Vec<String> = self.ocr_languages.iter().cloned().collect();
        if langs.is_empty() {
            self.optimize_result_summary =
                Some("Select at least one OCR language (eng, sin, or tam).".to_string());
            return;
        }
        let job_id = self.begin_job();
        self.busy_filename = Some(file_label(&src));
        self.optimize_result_summary = Some(format!(
            "⏳ Checking & running OCR on {} in background...",
            file_label(&src)
        ));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let pack_mgr = self.pack_manager();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let outcome = bg
                .spawn(async move {
                    let mut cat = tss_catalog::Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store);
                    let engine = DefaultPdfEngine;
                    let mut session = OcrSession::open(
                        cat.as_mut(),
                        &checker,
                        &engine,
                        &src,
                        langs,
                        None,
                        None,
                    )
                    .map_err(|e| format!("OCR check failed: {e}"))?;

                    if session.already_searchable {
                        return Ok((
                            session,
                            "Already searchable — existing text shown.".to_string(),
                        ));
                    }
                    let tess = TesseractAdapter::system_default();
                    let summary = match session.run_ocr(&tess, &pack_mgr, None) {
                        Ok(count) => format!(
                            "Processed {count} page(s). Review recognized text and click Save searchable PDF."
                        ),
                        Err(e) => format!("OCR stopped: {e}"),
                    };
                    Ok((session, summary))
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != job_id {
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                app.reload_catalog_state();
                match outcome {
                    Ok((session, summary)) => {
                        app.ocr_selected_page = 1;
                        app.ocr_session = Some(session);
                        app.optimize_result_summary = Some(summary);
                        app.refresh_ocr_preview(cx);
                    }
                    Err(msg) => {
                        app.optimize_result_summary = Some(msg);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn prompt_save_ocr_pdf(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.ocr_session.as_ref() else {
            return;
        };
        let engine = DefaultPdfEngine;
        let prepared = match session.prepare_searchable_pdf(&engine, &self.temp_store, true) {
            Ok(p) => p,
            Err(e) => {
                self.optimize_result_summary = Some(format!("Cannot save searchable PDF: {e}"));
                return;
            }
        };
        let dir = self
            .optimize_source
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&self.save_folder(&dir), Some("Report-searchable.pdf"));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let res = prepared.save_as(&dest);
                prepared.discard();
                let _ = this.update(cx, |app, cx| {
                    match res {
                        Ok(()) => {
                            if let Some(parent) = dest.parent() {
                                app.refresh_location_async(parent.to_path_buf(), cx);
                            }
                            app.optimize_result_summary =
                                Some(format!("Saved searchable PDF to {}", dest.display()));
                        }
                        Err(e) => {
                            app.optimize_result_summary = Some(format!("Save failed: {e}"));
                        }
                    }
                    cx.notify();
                });
            } else {
                prepared.discard();
            }
        })
        .detach();
    }

    pub(crate) fn render_optimize_workspace(
        &self,
        mode: OptimizeMode,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let tabs = [
            (OptimizeMode::Compress, TextKey::CompressPdf),
            (OptimizeMode::Repair, TextKey::RepairPdf),
            (OptimizeMode::Ocr, TextKey::OcrPdf),
        ];

        let header = div()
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
                    .id("opt-back")
                    .px_3()
                    .py_1()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.set_optimize_source(None);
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
                    .flex()
                    .flex_wrap()
                    .p_1()
                    .bg(p.sidebar_bg)
                    .rounded_lg()
                    .gap_1()
                    .children(tabs.iter().enumerate().map(|(i, (m, key))| {
                        let m = *m;
                        let sel = m == mode;
                        div()
                            .id(SharedString::from(format!("opt-tab-{i}")))
                            .px_3()
                            .py_1()
                            .rounded(px(7.))
                            .border_1()
                            .border_color(if sel { p.border } else { p.sidebar_bg })
                            .bg(if sel { p.surface } else { p.sidebar_bg })
                            .text_color(if sel { p.accent } else { p.text })
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.controller.screen = AppScreen::OptimizeWorkspace(m);
                                app.optimize_result_summary = None;
                                cx.notify();
                            }))
                            .child(t(lang, *key))
                    })),
            )
            .child(
                div()
                    .id("opt-pick-pdf")
                    .px_3()
                    .py_1()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.prompt_pick_optimize_pdf(cx);
                    }))
                    .child("Choose PDF"),
            );

        let src_label = self
            .optimize_source
            .as_ref()
            .map(|s| file_label(s))
            .unwrap_or_else(|| "No PDF selected".to_string());

        let body = match mode {
            OptimizeMode::Compress | OptimizeMode::Repair => {
                let is_compress = mode == OptimizeMode::Compress;
                let default_name = if is_compress {
                    "Report-compressed.pdf"
                } else {
                    "Report-repaired.pdf"
                };
                div()
                    .id("opt-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().font_weight(gpui::FontWeight::BOLD).child(format!(
                        "{}: {}",
                        if is_compress {
                            t(lang, TextKey::CompressPdf)
                        } else {
                            t(lang, TextKey::RepairPdf)
                        },
                        src_label
                    )))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("run-opt-compact")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if is_compress {
                                            app.execute_compress(cx);
                                        } else {
                                            app.execute_repair(cx);
                                        }
                                    }))
                                    .child(if is_compress {
                                        "Preserve image quality · Compress"
                                    } else {
                                        "Attempt repair"
                                    }),
                            )
                            .children(self.prepared_single.is_some().then(|| {
                                div()
                                    .id("save-opt-compact")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let dir = app
                                            .optimize_source
                                            .as_ref()
                                            .and_then(|s| s.parent())
                                            .map(Path::to_path_buf)
                                            .unwrap_or_else(|| PathBuf::from("."));
                                        let rx = cx.prompt_for_new_path(
                                            &app.save_folder(&dir),
                                            Some(default_name),
                                        );
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(dest))) = rx.await {
                                                let _ = this.update(cx, |app, cx| {
                                                    if let Some(o) = app.prepared_single.as_ref() {
                                                        match o.save_as(&dest) {
                                                            Ok(()) => {
                                                                app.optimize_result_summary =
                                                                    Some(format!(
                                                                        "Saved to {}",
                                                                        dest.display()
                                                                    ));
                                                            }
                                                            Err(e) => {
                                                                app.optimize_result_summary = Some(
                                                                    format!("Save failed: {e}"),
                                                                );
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }))
                                    .child(t(lang, TextKey::SaveAs))
                            })),
                    )
                    .children(self.optimize_result_summary.clone().map(|msg| {
                        div()
                            .p_4()
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child(msg)
                    }))
                    .into_any_element()
            }
            OptimizeMode::Ocr => {
                let installed = &self.cached_engines.installed_ocr_packs;
                let recognized_text = self
                    .ocr_session
                    .as_ref()
                    .and_then(|s| s.page_states.get(&self.ocr_selected_page))
                    .map(|st| match st {
                        PageOcrState::Recognized { text, languages } => {
                            format!("[Recognized ({})]\n{text}", languages.join("+"))
                        }
                        PageOcrState::ExistingText(text) => format!("[Existing text]\n{text}"),
                        PageOcrState::NotProcessed => "Run OCR to see recognized text.".to_string(),
                        PageOcrState::OutsideSelectedRange => "Outside selected range.".to_string(),
                        PageOcrState::NoTextFound => "No text found on this page.".to_string(),
                        PageOcrState::RecognitionFailed(e) => format!("Recognition failed: {e}"),
                    })
                    .unwrap_or_else(|| "Run OCR to see recognized text.".to_string());

                let is_compact = self.viewport_width < 920.;
                let source_pane = div()
                    .id("ocr-source-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_xs().text_color(p.text_muted).child(format!(
                        "Source page · {} (page {})",
                        src_label, self.ocr_selected_page
                    )))
                    .child(if let Some(png) = self.ocr_preview_png.clone() {
                        img(png)
                            .max_w_full()
                            .max_h(px(620.0))
                            .object_fit(ObjectFit::Contain)
                            .into_any_element()
                    } else {
                        div()
                            .text_sm()
                            .text_color(p.text_muted)
                            .child("Select a PDF and run OCR to preview the source page.")
                            .into_any_element()
                    });

                let copy_ocr_text = recognized_text.clone();
                let result_pane = div()
                    .id("ocr-text-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .id("ocr-copy-text")
                            .px_3()
                            .py_1()
                            .rounded(px(7.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.bg)
                            .text_xs()
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    copy_ocr_text.clone(),
                                ));
                                app.optimize_result_summary =
                                    Some("Copied recognized text to clipboard.".to_string());
                                cx.notify();
                            }))
                            .child("Copy recognized text"),
                    )
                    .child(recognized_text);

                div()
                    .id("ocr-workspace")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child("Languages:")
                                    .children(["eng", "sin", "tam"].iter().enumerate().map(
                                        |(i, code)| {
                                            let code_str = (*code).to_string();
                                            let sel = self.ocr_languages.contains(*code);
                                            let inst = installed.iter().any(|p| p == code);
                                            div()
                                                .id(SharedString::from(format!("ocr-lang-{i}")))
                                                .px_3()
                                                .py_1()
                                                .rounded(px(7.))
                                                .border_1()
                                                .border_color(if sel { p.accent } else { p.border })
                                                .bg(if sel { p.accent } else { p.surface })
                                                .text_color(if sel {
                                                    p.accent_text
                                                } else {
                                                    p.text
                                                })
                                                .cursor_pointer()
                                                .hover(|s| s.opacity(0.8))
                                                .active(|s| s.opacity(0.62))
                                                .on_click(cx.listener(move |app, _, _, cx| {
                                                    if !app.ocr_languages.remove(&code_str) {
                                                        app.ocr_languages.insert(code_str.clone());
                                                    }
                                                    cx.notify();
                                                }))
                                                .child(format!(
                                                    "{}{}",
                                                    match *code {
                                                        "sin" => "සිංහල",
                                                        "tam" => "தமிழ்",
                                                        _ => "English",
                                                    },
                                                    if inst { "" } else { " · Missing" }
                                                ))
                                        },
                                    )),
                            )
                            .children(is_compact.then(|| {
                                div()
                                    .id("ocr-compact-toggle")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(7.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.surface)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.ocr_compact_show_result = !app.ocr_compact_show_result;
                                        cx.notify();
                                    }))
                                    .child(if self.ocr_compact_show_result {
                                        "Show Source"
                                    } else {
                                        "Show Result"
                                    })
                            })),
                    )
                    .child(if is_compact {
                        if self.ocr_compact_show_result {
                            div().flex_1().min_h(px(160.)).flex().child(result_pane)
                        } else {
                            div().flex_1().min_h(px(160.)).flex().child(source_pane)
                        }
                    } else {
                        div()
                            .flex_1()
                            .min_h(px(160.))
                            .flex()
                            .flex_row()
                            .gap_4()
                            .child(source_pane)
                            .child(result_pane)
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(
                                div().max_w_full().truncate().child(
                                    self.optimize_result_summary.clone().unwrap_or_default(),
                                ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("ocr-prev-page")
                                            .px_3()
                                            .py_2()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(|app, _, _, cx| {
                                                app.ocr_selected_page =
                                                    app.ocr_selected_page.saturating_sub(1).max(1);
                                                app.refresh_ocr_preview(cx);
                                                cx.notify();
                                            }))
                                            .child("‹ Prev page"),
                                    )
                                    .child(
                                        div()
                                            .id("ocr-next-page")
                                            .px_3()
                                            .py_2()
                                            .rounded_md()
                                            .border_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(|app, _, _, cx| {
                                                let max_p = app
                                                    .ocr_session
                                                    .as_ref()
                                                    .map(|s| s.page_count)
                                                    .unwrap_or(1)
                                                    .max(1);
                                                app.ocr_selected_page =
                                                    (app.ocr_selected_page + 1).min(max_p);
                                                app.refresh_ocr_preview(cx);
                                                cx.notify();
                                            }))
                                            .child("Next page ›"),
                                    )
                                    .child(
                                        div()
                                            .id("run-ocr-btn")
                                            .px_4()
                                            .py_2()
                                            .rounded_md()
                                            .bg(p.accent)
                                            .text_color(p.accent_text)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(|app, _, _, cx| {
                                                app.execute_ocr(cx);
                                                cx.notify();
                                            }))
                                            .child(t(lang, TextKey::RunOcr)),
                                    )
                                    .children(self.ocr_session.is_some().then(|| {
                                        div()
                                            .id("save-ocr-btn")
                                            .px_4()
                                            .py_2()
                                            .rounded_md()
                                            .bg(p.success)
                                            .text_color(p.accent_text)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(|app, _, _, cx| {
                                                app.prompt_save_ocr_pdf(cx);
                                            }))
                                            .child(t(lang, TextKey::SaveSearchablePdf))
                                    })),
                            ),
                    )
                    .into_any_element()
            }
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(header)
            .children(self.render_workspace_busy_banner(p, cx))
            .child(body)
    }
}
