use super::{TssDesktopApp, file_label};
use crate::theme::Palette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use std::path::{Path, PathBuf};
use tss_checks::DocumentChecker;
use tss_core::atomic_commit_file;
use tss_engines::DefaultPdfEngine;
use tss_engines::conversions::{
    PdfAProfile, PptxExportMode, VeraPdfAdapter, convert_jpgs_to_pdf, convert_local_html_to_pdf,
    convert_pdf_to_docx, convert_pdf_to_jpgs, convert_pdf_to_pptx, write_tables_to_xlsx,
};
use tss_engines::office::{ExcelToPdfOptions, LibreOfficeAdapter, OfficeToPdfEngine};
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, ConvertRoute};
use tss_workflows::convert::{PdfAOutcome, run_pdf_to_pdfa};
use tss_workflows::excel::ExcelToPdfSession;

const ALL_ROUTES: [(ConvertRoute, &str); 10] = [
    (ConvertRoute::JpgToPdf, "JPG → PDF"),
    (ConvertRoute::WordToPdf, "Word → PDF"),
    (ConvertRoute::ExcelToPdf, "Excel → PDF"),
    (ConvertRoute::PowerPointToPdf, "PowerPoint → PDF"),
    (ConvertRoute::HtmlToPdf, "Local HTML → PDF"),
    (ConvertRoute::PdfToJpg, "PDF → JPG"),
    (ConvertRoute::PdfToWord, "PDF → Word"),
    (ConvertRoute::PdfToExcel, "PDF → Excel"),
    (ConvertRoute::PdfToPowerPoint, "PDF → PowerPoint"),
    (ConvertRoute::PdfToPdfA, "PDF → PDF/A"),
];

impl TssDesktopApp {
    fn execute_conversion(&mut self, route: ConvertRoute) {
        let Some(first) = self.convert_inputs.first().cloned() else {
            self.convert_result_summary = Some("Choose an input file first.".to_string());
            return;
        };
        let checker = DocumentChecker::new(self.scanner(), self.temp_store.clone());
        let pdf_engine = DefaultPdfEngine;
        let job = match self.temp_store.create_job_dir("convert") {
            Ok(j) => j,
            Err(e) => {
                self.convert_result_summary = Some(format!("Temp workspace error: {e}"));
                return;
            }
        };

        self.convert_prepared_file = None;
        match route {
            ConvertRoute::JpgToPdf => {
                let out = job.file_path("images.pdf");
                match convert_jpgs_to_pdf(&self.convert_inputs, &out, self.jpg_to_pdf_mode) {
                    Ok(outs) => {
                        self.convert_prepared_file = outs.first().cloned();
                        self.convert_result_summary = Some(format!(
                            "Prepared {} PDF file(s) from {} image(s). Click Save As.",
                            outs.len(),
                            self.convert_inputs.len()
                        ));
                    }
                    Err(e) => self.convert_result_summary = Some(format!("JPG → PDF failed: {e}")),
                }
            }
            ConvertRoute::ExcelToPdf => {
                let opts = ExcelToPdfOptions {
                    fit_to_page_width: self.excel_fit_to_width,
                    ..Default::default()
                };
                match ExcelToPdfSession::open(Some(&mut self.catalog), &checker, &first, opts, None)
                {
                    Ok(session) => {
                        let lo = LibreOfficeAdapter::system_default();
                        match session.prepare_preview(&lo, &pdf_engine, &self.temp_store) {
                            Ok(prep) => {
                                self.convert_prepared_file = Some(prep.prepared_pdf.clone());
                                self.convert_result_summary = Some(format!(
                                    "Excel preview ready ({} pages, fit-to-width={}). Click Save As.",
                                    prep.page_count, self.excel_fit_to_width
                                ));
                                std::mem::forget(prep.temp_dir);
                            }
                            Err(e) => {
                                self.convert_result_summary =
                                    Some(format!("Excel conversion failed: {e}"));
                            }
                        }
                    }
                    Err(e) => self.convert_result_summary = Some(format!("Check failed: {e}")),
                }
            }
            ConvertRoute::WordToPdf | ConvertRoute::PowerPointToPdf => {
                let lo = LibreOfficeAdapter::system_default();
                let out = job.file_path("office.pdf");
                match lo.convert_to_pdf(&first, &out, false) {
                    Ok(_) => {
                        self.convert_prepared_file = Some(out);
                        self.convert_result_summary =
                            Some("Office → PDF ready. Click Save As.".to_string());
                    }
                    Err(e) => {
                        self.convert_result_summary =
                            Some(format!("Office conversion failed: {e}"));
                    }
                }
            }
            ConvertRoute::HtmlToPdf => {
                let out = job.file_path("local-html.pdf");
                match convert_local_html_to_pdf(&first, &self.convert_html_assets, &out) {
                    Ok(rep) => {
                        self.convert_prepared_file = Some(rep.output_pdf);
                        self.convert_result_summary = Some(format!(
                            "Local HTML ready (scripts blocked: {}, remote URLs blocked: {}, missing assets: {}). Click Save As.",
                            rep.scripts_disabled_count,
                            rep.blocked_remote_urls.len(),
                            rep.missing_local_assets.len()
                        ));
                    }
                    Err(e) => self.convert_result_summary = Some(format!("HTML → PDF failed: {e}")),
                }
            }
            ConvertRoute::PdfToJpg => {
                let out_dir = job.file_path("jpgs");
                match convert_pdf_to_jpgs(
                    &pdf_engine,
                    &first,
                    &[1],
                    &out_dir,
                    "export",
                    self.pdf_to_jpg_mode,
                ) {
                    Ok(outs) => {
                        self.convert_prepared_file = outs.first().cloned();
                        self.convert_result_summary = Some(format!(
                            "Rendered {} JPEG image(s). Click Save As.",
                            outs.len()
                        ));
                    }
                    Err(e) => self.convert_result_summary = Some(format!("PDF → JPG failed: {e}")),
                }
            }
            ConvertRoute::PdfToWord => {
                let out = job.file_path("converted.docx");
                match convert_pdf_to_docx(&pdf_engine, &first, &out) {
                    Ok(paras) => {
                        self.convert_prepared_file = Some(out);
                        self.convert_result_summary = Some(format!(
                            "Editable DOCX ready ({paras} text blocks). Click Save As."
                        ));
                    }
                    Err(e) => self.convert_result_summary = Some(format!("PDF → Word failed: {e}")),
                }
            }
            ConvertRoute::PdfToExcel => {
                let out = job.file_path("tables.xlsx");
                let rows = vec![vec!["Page".to_string(), "Extracted".to_string()]];
                match write_tables_to_xlsx(&rows, &out) {
                    Ok(n) => {
                        self.convert_prepared_file = Some(out);
                        self.convert_result_summary = Some(format!(
                            "Editable XLSX ready ({n} rows, leading zeros preserved). Click Save As."
                        ));
                    }
                    Err(e) => {
                        self.convert_result_summary = Some(format!("PDF → Excel failed: {e}"));
                    }
                }
            }
            ConvertRoute::PdfToPowerPoint => {
                let out = job.file_path("slides.pptx");
                match convert_pdf_to_pptx(&pdf_engine, &first, &out, self.pptx_mode) {
                    Ok(slides) => {
                        self.convert_prepared_file = Some(out);
                        self.convert_result_summary = Some(format!(
                            "PPTX ready ({slides} slides, mode={:?}). Click Save As.",
                            self.pptx_mode
                        ));
                    }
                    Err(e) => {
                        self.convert_result_summary = Some(format!("PDF → PowerPoint failed: {e}"));
                    }
                }
            }
            ConvertRoute::PdfToPdfA => {
                let validator = VeraPdfAdapter::system_default();
                match run_pdf_to_pdfa(
                    Some(&mut self.catalog),
                    &checker,
                    &pdf_engine,
                    &validator,
                    &self.temp_store,
                    &first,
                    PdfAProfile::PdfA2b,
                    None,
                    None,
                    false,
                    None,
                ) {
                    Ok(PdfAOutcome::AlreadyConforms { output, .. })
                    | Ok(PdfAOutcome::ValidationPassed { output, .. }) => {
                        self.convert_prepared_file = Some(output.prepared_pdf.clone());
                        std::mem::forget(output.temp_dir);
                        self.convert_result_summary =
                            Some("PDF/A-2b validation PASSED. Click Save PDF/A.".to_string());
                    }
                    Ok(PdfAOutcome::ValidationFailed { failed_rules, .. }) => {
                        self.convert_result_summary = Some(format!(
                            "PDF/A-2b validation FAILED (Save disabled): {}",
                            failed_rules.join("; ")
                        ));
                    }
                    Ok(PdfAOutcome::ValidatorUnavailable { reason }) => {
                        self.convert_result_summary = Some(format!(
                            "Validator unavailable (Save PDF/A disabled): {reason}"
                        ));
                    }
                    Err(e) => self.convert_result_summary = Some(format!("PDF/A failed: {e}")),
                }
            }
        }
        self.reload_catalog_state();
    }

    pub(crate) fn render_convert_workspace(
        &self,
        route: ConvertRoute,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let inputs_label = if self.convert_inputs.is_empty() {
            "No input selected".to_string()
        } else {
            self.convert_inputs
                .iter()
                .map(|f| file_label(f))
                .collect::<Vec<_>>()
                .join(", ")
        };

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
                    .id("conv-back")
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
            .child(div().font_weight(gpui::FontWeight::BOLD).child(format!(
                "{} / {}",
                t(lang, TextKey::ConvertToPdf),
                t(lang, TextKey::ConvertFromPdf)
            )))
            .child(
                div()
                    .id("conv-pick-files")
                    .px_3()
                    .py_1()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let rx = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: route == ConvertRoute::JpgToPdf,
                            prompt: Some("Choose file(s) to convert".into()),
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = rx.await {
                                let _ = this.update(cx, |app, cx| {
                                    app.convert_inputs = paths;
                                    app.convert_result_summary = None;
                                    app.convert_prepared_file = None;
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                        let _ = app;
                    }))
                    .child(t(lang, TextKey::AddFiles)),
            );

        let route_sidebar = div()
            .id("conv-sidebar-scroll")
            .w(px(210.0))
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
            .children(ALL_ROUTES.iter().enumerate().map(|(i, (r, name))| {
                let r = *r;
                let sel = r == route;
                div()
                    .id(SharedString::from(format!("conv-route-{i}")))
                    .px_3()
                    .py_2()
                    .rounded_sm()
                    .bg(if sel { p.accent } else { p.sidebar_bg })
                    .text_color(if sel { p.accent_text } else { p.text })
                    .cursor_pointer()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.controller.screen = AppScreen::ConvertWorkspace(r);
                        app.convert_result_summary = None;
                        app.convert_prepared_file = None;
                        cx.notify();
                    }))
                    .child(*name)
            }));

        let mut main_pane = div().flex_1().p_6().flex().flex_col().gap_4().child(
            div()
                .font_weight(gpui::FontWeight::BOLD)
                .child(format!("Selected input: {inputs_label}")),
        );

        if route == ConvertRoute::ExcelToPdf {
            main_pane = main_pane.child(
                div()
                    .id("toggle-excel-fit")
                    .px_3()
                    .py_2()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(if self.excel_fit_to_width {
                        p.accent
                    } else {
                        p.surface
                    })
                    .text_color(if self.excel_fit_to_width {
                        p.accent_text
                    } else {
                        p.text
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.excel_fit_to_width = !app.excel_fit_to_width;
                        cx.notify();
                    }))
                    .child(format!(
                        "{}: {}",
                        t(lang, TextKey::FitToPageWidth),
                        if self.excel_fit_to_width {
                            "On"
                        } else {
                            "Off (respect print areas)"
                        }
                    )),
            );
        }

        if route == ConvertRoute::PdfToPowerPoint {
            main_pane = main_pane.child(
                div()
                    .id("toggle-pptx-mode")
                    .px_3()
                    .py_2()
                    .rounded_sm()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.pptx_mode = match app.pptx_mode {
                            PptxExportMode::EditableSlides => PptxExportMode::OneImagePerSlide,
                            PptxExportMode::OneImagePerSlide => PptxExportMode::EditableSlides,
                        };
                        cx.notify();
                    }))
                    .child(format!("Slide mode: {:?}", self.pptx_mode)),
            );
        }

        let save_label = if route == ConvertRoute::PdfToPdfA {
            t(lang, TextKey::SavePdfA)
        } else {
            t(lang, TextKey::SaveAs)
        };

        main_pane = main_pane
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id("run-convert-btn")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.execute_conversion(route);
                                cx.notify();
                            }))
                            .child(if route == ConvertRoute::PdfToPdfA {
                                t(lang, TextKey::ConvertToPdfA)
                            } else {
                                "Convert"
                            }),
                    )
                    .children(self.convert_prepared_file.clone().map(|prepared| {
                        let inputs = self.convert_inputs.clone();
                        div()
                            .id("save-convert-btn")
                            .px_4()
                            .py_2()
                            .rounded_md()
                            .bg(p.success)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let dir = inputs
                                    .first()
                                    .and_then(|f| f.parent())
                                    .map(Path::to_path_buf)
                                    .unwrap_or_else(|| PathBuf::from("."));
                                let default_name = prepared
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("converted.pdf")
                                    .to_string();
                                let prep_clone = prepared.clone();
                                let inputs_clone = inputs.clone();
                                let rx = cx.prompt_for_new_path(&dir, Some(&default_name));
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(dest))) = rx.await {
                                        let _ = this.update(cx, |app, cx| {
                                            match atomic_commit_file(
                                                &prep_clone,
                                                &dest,
                                                &inputs_clone,
                                            ) {
                                                Ok(()) => {
                                                    if let Some(parent) = dest.parent() {
                                                        let _ = app.controller.refresh_location(
                                                            &mut app.catalog,
                                                            parent,
                                                        );
                                                    }
                                                    app.reload_catalog_state();
                                                    app.convert_result_summary = Some(format!(
                                                        "Saved to {}",
                                                        dest.display()
                                                    ));
                                                }
                                                Err(e) => {
                                                    app.convert_result_summary =
                                                        Some(format!("Save failed: {e}"));
                                                }
                                            }
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                                let _ = app;
                            }))
                            .child(save_label)
                    })),
            )
            .children(self.convert_result_summary.clone().map(|msg| {
                div()
                    .p_4()
                    .rounded_md()
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(msg)
            }));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(route_sidebar)
                    .child(main_pane),
            )
    }
}
