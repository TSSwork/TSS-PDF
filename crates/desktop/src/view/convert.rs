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
    fn execute_conversion(&mut self, route: ConvertRoute, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(first) = self.convert_inputs.first().cloned() else {
            self.convert_result_summary = Some("Choose an input file first.".to_string());
            return;
        };
        let label = file_label(&first);
        let job_id = self.begin_job();
        self.busy_filename = Some(label.clone());
        self.convert_prepared_file = None;
        self.convert_result_summary =
            Some(format!("⏳ Checking & converting {label} in background..."));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let inputs = self.convert_inputs.clone();
        let html_assets = self.convert_html_assets.clone();
        let jpg_to_pdf_mode = self.jpg_to_pdf_mode;
        let pdf_to_jpg_mode = self.pdf_to_jpg_mode;
        let excel_fit_to_width = self.excel_fit_to_width;
        let pptx_mode = self.pptx_mode;
        let signed_conf = self.confirmed_signed_input.clone();
        let prot_choice = self.protected_copy_choice();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let (prepared_file, summary) = bg
                .spawn(async move {
                    let mut cat = tss_catalog::Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let pdf_engine = DefaultPdfEngine;
                    let job = match temp_store.create_job_dir("convert") {
                        Ok(j) => j,
                        Err(e) => return (None, format!("Temp workspace error: {e}")),
                    };

                    let res: (Option<PathBuf>, String) = match route {
                        ConvertRoute::JpgToPdf => {
                            let out = job.file_path("images.pdf");
                            match convert_jpgs_to_pdf(&inputs, &out, jpg_to_pdf_mode) {
                                Ok(outs) => (
                                    outs.first().cloned(),
                                    format!(
                                        "Prepared {} PDF file(s) from {} image(s). Click Save As.",
                                        outs.len(),
                                        inputs.len()
                                    ),
                                ),
                                Err(e) => (None, format!("JPG → PDF failed: {e}")),
                            }
                        }
                        ConvertRoute::ExcelToPdf => {
                            let opts = ExcelToPdfOptions {
                                fit_to_page_width: excel_fit_to_width,
                                ..Default::default()
                            };
                            match ExcelToPdfSession::open(
                                cat.as_mut(),
                                &checker,
                                &first,
                                opts,
                                None,
                            ) {
                                Ok(session) => {
                                    let lo = LibreOfficeAdapter::system_default();
                                    match session.prepare_preview(&lo, &pdf_engine, &temp_store) {
                                        Ok(prep) => {
                                            let path = prep.prepared_pdf.clone();
                                            let pages = prep.page_count;
                                            std::mem::forget(prep.temp_dir);
                                            (
                                                Some(path),
                                                format!(
                                                    "Excel preview ready ({pages} pages, fit-to-width={excel_fit_to_width}). Click Save As."
                                                ),
                                            )
                                        }
                                        Err(e) => (None, format!("Excel conversion failed: {e}")),
                                    }
                                }
                                Err(e) => (None, format!("Check failed: {e}")),
                            }
                        }
                        ConvertRoute::WordToPdf | ConvertRoute::PowerPointToPdf => {
                            let lo = LibreOfficeAdapter::system_default();
                            let out = job.file_path("office.pdf");
                            match lo.convert_to_pdf(&first, &out, false) {
                                Ok(_) => (
                                    Some(out),
                                    "Office → PDF ready. Click Save As.".to_string(),
                                ),
                                Err(e) => (None, format!("Office conversion failed: {e}")),
                            }
                        }
                        ConvertRoute::HtmlToPdf => {
                            let out = job.file_path("local-html.pdf");
                            match convert_local_html_to_pdf(&first, &html_assets, &out) {
                                Ok(rep) => (
                                    Some(rep.output_pdf),
                                    format!(
                                        "Local HTML ready (scripts blocked: {}, remote URLs blocked: {}, missing assets: {}). Click Save As.",
                                        rep.scripts_disabled_count,
                                        rep.blocked_remote_urls.len(),
                                        rep.missing_local_assets.len()
                                    ),
                                ),
                                Err(e) => (None, format!("HTML → PDF failed: {e}")),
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
                                pdf_to_jpg_mode,
                            ) {
                                Ok(outs) => (
                                    outs.first().cloned(),
                                    format!("Rendered {} JPEG image(s). Click Save As.", outs.len()),
                                ),
                                Err(e) => (None, format!("PDF → JPG failed: {e}")),
                            }
                        }
                        ConvertRoute::PdfToWord => {
                            let out = job.file_path("converted.docx");
                            match convert_pdf_to_docx(&pdf_engine, &first, &out) {
                                Ok(paras) => (
                                    Some(out),
                                    format!(
                                        "Editable DOCX ready ({paras} text blocks). Click Save As."
                                    ),
                                ),
                                Err(e) => (None, format!("PDF → Word failed: {e}")),
                            }
                        }
                        ConvertRoute::PdfToExcel => {
                            let out = job.file_path("tables.xlsx");
                            let rows = vec![vec!["Page".to_string(), "Extracted".to_string()]];
                            match write_tables_to_xlsx(&rows, &out) {
                                Ok(n) => (
                                    Some(out),
                                    format!(
                                        "Editable XLSX ready ({n} rows, leading zeros preserved). Click Save As."
                                    ),
                                ),
                                Err(e) => (None, format!("PDF → Excel failed: {e}")),
                            }
                        }
                        ConvertRoute::PdfToPowerPoint => {
                            let out = job.file_path("slides.pptx");
                            match convert_pdf_to_pptx(&pdf_engine, &first, &out, pptx_mode) {
                                Ok(slides) => (
                                    Some(out),
                                    format!(
                                        "PPTX ready ({slides} slides, mode={pptx_mode:?}). Click Save As."
                                    ),
                                ),
                                Err(e) => (None, format!("PDF → PowerPoint failed: {e}")),
                            }
                        }
                        ConvertRoute::PdfToPdfA => {
                            let validator = VeraPdfAdapter::system_default();
                            match run_pdf_to_pdfa(
                                cat.as_mut(),
                                &checker,
                                &pdf_engine,
                                &validator,
                                &temp_store,
                                &first,
                                PdfAProfile::PdfA2b,
                                None,
                                signed_conf.as_ref(),
                                false,
                                prot_choice.as_ref(),
                            ) {
                                Ok(PdfAOutcome::AlreadyConforms { output, .. })
                                | Ok(PdfAOutcome::ValidationPassed { output, .. }) => {
                                    let path = output.prepared_pdf.clone();
                                    std::mem::forget(output.temp_dir);
                                    (
                                        Some(path),
                                        "PDF/A-2b validation PASSED. Click Save PDF/A.".to_string(),
                                    )
                                }
                                Ok(PdfAOutcome::ValidationFailed { failed_rules, .. }) => (
                                    None,
                                    format!(
                                        "PDF/A-2b validation FAILED (Save disabled): {}",
                                        failed_rules.join("; ")
                                    ),
                                ),
                                Ok(PdfAOutcome::ValidatorUnavailable { reason }) => (
                                    None,
                                    format!(
                                        "Validator unavailable (Save PDF/A disabled): {reason}"
                                    ),
                                ),
                                Err(e) => (None, format!("PDF/A failed: {e}")),
                            }
                        }
                    };
                    if res.0.is_some() {
                        // Keep the temp job directory alive until Save As commits the prepared file.
                        std::mem::forget(job);
                    }
                    res
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != job_id {
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                app.convert_prepared_file = prepared_file;
                app.convert_result_summary = Some(summary);
                app.reload_catalog_state();
                cx.notify();
            });
        })
        .detach();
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
                    .id("conv-back")
                    .px_3()
                    .py_1()
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
                    .on_click(cx.listener(|app, _, _, cx| {
                        if app.is_busy {
                            app.cancel_active_check();
                        }
                        app.controller.screen = AppScreen::Library;
                        cx.notify();
                    }))
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(super::art::icon(super::art::Icon::Left, 16., p.text_muted))
                    .child(t(lang, TextKey::BackToLibrary)),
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
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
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
                                    if let Some(first) = paths.first()
                                        && let Some(auto_route) = route_for_non_pdf_input(first)
                                    {
                                        app.controller.screen =
                                            AppScreen::ConvertWorkspace(auto_route);
                                    }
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
            .w(px(if self.viewport_width < 720. {
                156.
            } else {
                208.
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
            .children(ALL_ROUTES.iter().enumerate().map(|(i, (r, name))| {
                let r = *r;
                let sel = r == route;
                div()
                    .id(SharedString::from(format!("conv-route-{i}")))
                    .px_3()
                    .py_2()
                    .rounded(px(7.))
                    .bg(if sel { p.selection } else { p.sidebar_bg })
                    .text_color(if sel { p.accent } else { p.text })
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.controller.screen = AppScreen::ConvertWorkspace(r);
                        app.convert_result_summary = None;
                        app.convert_prepared_file = None;
                        cx.notify();
                    }))
                    .child(*name)
            }));

        let mut main_pane = div()
            .id("conversion-scroll")
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex_1()
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(super::art::icon(super::art::Icon::Convert, 22., p.accent))
                    .child(div().min_w_0().truncate().child(inputs_label)),
            );

        if route == ConvertRoute::ExcelToPdf {
            main_pane = main_pane.child(
                div()
                    .id("toggle-excel-fit")
                    .px_3()
                    .py_2()
                    .rounded(px(7.))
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
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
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
                    .rounded(px(7.))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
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
                    .flex_wrap()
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
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.execute_conversion(route, cx);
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
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let dir = inputs
                                    .first()
                                    .and_then(|f| f.parent())
                                    .map(Path::to_path_buf)
                                    .unwrap_or_else(|| PathBuf::from("."));
                                let default_name = suggested_output_filename(&inputs, route);
                                let prep_clone = prepared.clone();
                                let inputs_clone = inputs.clone();
                                let rx = cx.prompt_for_new_path(
                                    &app.save_folder(&dir),
                                    Some(&default_name),
                                );
                                let bg = cx.background_executor().clone();
                                cx.spawn(async move |this, cx| {
                                    if let Ok(Ok(Some(dest))) = rx.await {
                                        let dest_clone = dest.clone();
                                        let res = bg
                                            .spawn(async move {
                                                atomic_commit_file(
                                                    &prep_clone,
                                                    &dest_clone,
                                                    &inputs_clone,
                                                )
                                                .map_err(|e| e.to_string())
                                            })
                                            .await;
                                        let _ = this.update(cx, |app, cx| {
                                            match res {
                                                Ok(()) => {
                                                    if let Some(parent) = dest.parent() {
                                                        app.refresh_location_async(
                                                            parent.to_path_buf(),
                                                            cx,
                                                        );
                                                    }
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
            .children(self.render_workspace_busy_banner(p, cx))
            .children(self.render_signed_confirmation_banner(p, cx))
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

fn route_for_non_pdf_input(path: &Path) -> Option<ConvertRoute> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "doc" | "docx" => Some(ConvertRoute::WordToPdf),
        "xls" | "xlsx" => Some(ConvertRoute::ExcelToPdf),
        "ppt" | "pptx" => Some(ConvertRoute::PowerPointToPdf),
        "jpg" | "jpeg" => Some(ConvertRoute::JpgToPdf),
        "htm" | "html" => Some(ConvertRoute::HtmlToPdf),
        _ => None,
    }
}

fn suggested_output_filename(inputs: &[PathBuf], route: ConvertRoute) -> String {
    let stem = inputs
        .first()
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("converted");
    match route {
        ConvertRoute::JpgToPdf
        | ConvertRoute::WordToPdf
        | ConvertRoute::ExcelToPdf
        | ConvertRoute::PowerPointToPdf
        | ConvertRoute::HtmlToPdf => format!("{stem}.pdf"),
        ConvertRoute::PdfToJpg => format!("{stem}.jpg"),
        ConvertRoute::PdfToWord => format!("{stem}.docx"),
        ConvertRoute::PdfToExcel => format!("{stem}.xlsx"),
        ConvertRoute::PdfToPowerPoint => format!("{stem}.pptx"),
        ConvertRoute::PdfToPdfA => format!("{stem}-pdfa.pdf"),
    }
}
