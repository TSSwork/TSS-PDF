use super::{TssDesktopApp, file_label};
use crate::theme::Palette;
use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled,
    Window, div, px,
};
use std::path::PathBuf;
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OptimizeMode, OrganizeMode};
use tss_workflows::reader::PrintScope;

#[derive(Debug, Clone)]
pub(crate) enum ContextMenuTarget {
    Document(PathBuf),
    Location(PathBuf),
    ReaderPage,
}

#[derive(Debug, Clone)]
pub(crate) struct ContextMenuState {
    pub position: Point<Pixels>,
    pub target: ContextMenuTarget,
}

impl TssDesktopApp {
    pub(crate) fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        target: ContextMenuTarget,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = Some(ContextMenuState { position, target });
        cx.notify();
    }

    pub(crate) fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn render_context_menu(
        &self,
        window: &Window,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.context_menu.as_ref()?;
        let lang = self.controller.settings.language;

        let vp = window.viewport_size();
        let vp_w: f32 = vp.width.into();
        let vp_h: f32 = vp.height.into();
        let menu_w = 230.0_f32;
        let est_h = match &menu.target {
            ContextMenuTarget::Document(_) => 340.0_f32,
            ContextMenuTarget::Location(_) => 140.0_f32,
            ContextMenuTarget::ReaderPage => 220.0_f32,
        };
        let raw_x: f32 = menu.position.x.into();
        let raw_y: f32 = menu.position.y.into();
        let x = raw_x.min((vp_w - menu_w - 8.0).max(8.0)).max(8.0);
        let y = raw_y.min((vp_h - est_h - 8.0).max(8.0)).max(8.0);

        let mut card = div()
            .id("context-menu-card")
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(menu_w))
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(p.border)
            .bg(p.surface)
            .text_color(p.text)
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
            });

        match &menu.target {
            ContextMenuTarget::Document(doc_path) => {
                let p_open = doc_path.clone();
                let p_check = doc_path.clone();
                let p_merge = doc_path.clone();
                let p_split = doc_path.clone();
                let p_compress = doc_path.clone();
                let p_ocr = doc_path.clone();
                let p_convert = doc_path.clone();
                let p_copy = doc_path.clone();
                let p_folder = doc_path.clone();
                let p_toggle = doc_path.clone();
                let is_checked = self.controller.library.checked_files.contains(doc_path);

                card = card
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .text_xs()
                            .text_color(p.text_muted)
                            .border_b_1()
                            .border_color(p.border)
                            .child(file_label(doc_path)),
                    )
                    .child(menu_item(
                        "ctx-open",
                        format!("{} / {}", t(lang, TextKey::Preview), t(lang, TextKey::Open)),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.open_in_reader(&p_open, None, cx);
                        }),
                    ))
                    .child(menu_item(
                        "ctx-check",
                        "Check now".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.batch_check_targets(vec![p_check.clone()], cx);
                        }),
                    ))
                    .child(menu_item(
                        "ctx-toggle-sel",
                        if is_checked {
                            "Uncheck from selection".to_string()
                        } else {
                            "Check for batch / merge".to_string()
                        },
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.controller.toggle_check(&p_toggle);
                            cx.notify();
                        }),
                    ))
                    .child(menu_sep(p))
                    .child(menu_item(
                        "ctx-merge",
                        t(lang, TextKey::MergePdfs).to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            if !app.controller.library.checked_files.contains(&p_merge) {
                                app.controller.toggle_check(&p_merge);
                            }
                            if let Err(e) = app.controller.open_merge_from_checked() {
                                app.status_message = Some(format!("Merge unavailable: {e}"));
                            }
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-split",
                        t(lang, TextKey::SplitPdf).to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.open_organize_single(OrganizeMode::Split, &p_split);
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-compress",
                        t(lang, TextKey::CompressPdf).to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.optimize_source = Some(p_compress.clone());
                            app.optimize_result_summary = None;
                            app.controller.screen =
                                AppScreen::OptimizeWorkspace(OptimizeMode::Compress);
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-ocr",
                        t(lang, TextKey::OcrPdf).to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.optimize_source = Some(p_ocr.clone());
                            app.optimize_result_summary = None;
                            app.ocr_session = None;
                            app.ocr_selected_page = 1;
                            app.controller.screen = AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                            app.refresh_ocr_preview(cx);
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-convert",
                        if p_convert
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                        {
                            t(lang, TextKey::ConvertFromPdf).to_string()
                        } else {
                            t(lang, TextKey::ConvertToPdf).to_string()
                        },
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            app.open_convert_for_path(&p_convert);
                            cx.notify();
                        }),
                    ))
                    .child(menu_sep(p))
                    .child(menu_item(
                        "ctx-copy-path",
                        "Copy file path".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            let path_str = p_copy.display().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(path_str.clone()));
                            app.status_message = Some(format!("Copied path: {path_str}"));
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-show-folder",
                        "Show in folder".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(parent) = p_folder.parent() {
                                open_in_file_manager(parent);
                                app.status_message =
                                    Some(format!("Opened folder {}", parent.display()));
                            }
                            cx.notify();
                        }),
                    ));
            }
            ContextMenuTarget::Location(root_path) => {
                let r_refresh = root_path.clone();
                let r_copy = root_path.clone();
                let r_open = root_path.clone();
                let r_remove = root_path.clone();

                card = card
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .text_xs()
                            .text_color(p.text_muted)
                            .border_b_1()
                            .border_color(p.border)
                            .child(file_label(root_path)),
                    )
                    .child(menu_item(
                        "ctx-loc-refresh",
                        "Refresh location".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            let _ = app
                                .controller
                                .refresh_location(&mut app.catalog, &r_refresh);
                            app.reload_catalog_state();
                            app.status_message =
                                Some(format!("Refreshed {}", file_label(&r_refresh)));
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-loc-open",
                        "Show in folder".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            open_in_file_manager(&r_open);
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-loc-copy",
                        "Copy folder path".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            let s = r_copy.display().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(s.clone()));
                            app.status_message = Some(format!("Copied folder path: {s}"));
                            cx.notify();
                        }),
                    ))
                    .child(menu_sep(p))
                    .child(menu_item(
                        "ctx-loc-remove",
                        "Remove from Library".to_string(),
                        p,
                        cx.listener(move |app, _, _, cx| {
                            app.context_menu = None;
                            let _ = app.catalog.remove_location(&r_remove);
                            if app.active_source_filter.as_ref() == Some(&r_remove) {
                                app.active_source_filter = None;
                            }
                            app.reload_catalog_state();
                            app.status_message = Some(format!(
                                "Removed {} from library (originals untouched)",
                                file_label(&r_remove)
                            ));
                            cx.notify();
                        }),
                    ));
            }
            ContextMenuTarget::ReaderPage => {
                card = card
                    .child(menu_item(
                        "ctx-rdr-copy",
                        "Copy page text".to_string(),
                        p,
                        cx.listener(|app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(r) = app.reader.as_ref() {
                                let txt = r
                                    .copy_page_text(r.current_page)
                                    .unwrap_or_default()
                                    .to_string();
                                cx.write_to_clipboard(ClipboardItem::new_string(txt));
                                app.status_message = Some("Copied page text to clipboard.".into());
                            }
                            cx.notify();
                        }),
                    ))
                    .child(menu_sep(p))
                    .child(menu_item(
                        "ctx-rdr-zoom-in",
                        "Zoom in (+25%)".to_string(),
                        p,
                        cx.listener(|app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(r) = app.reader.as_mut() {
                                r.zoom_percent = (r.zoom_percent + 25).min(300);
                            }
                            app.refresh_reader_preview(cx);
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-rdr-zoom-out",
                        "Zoom out (-25%)".to_string(),
                        p,
                        cx.listener(|app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(r) = app.reader.as_mut() {
                                r.zoom_percent = r.zoom_percent.saturating_sub(25).max(50);
                            }
                            app.refresh_reader_preview(cx);
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-rdr-zoom-reset",
                        "Reset zoom (100%)".to_string(),
                        p,
                        cx.listener(|app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(r) = app.reader.as_mut() {
                                r.zoom_percent = 100;
                            }
                            app.refresh_reader_preview(cx);
                            cx.notify();
                        }),
                    ))
                    .child(menu_sep(p))
                    .child(menu_item(
                        "ctx-rdr-print",
                        t(lang, TextKey::Print).to_string(),
                        p,
                        cx.listener(|app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(r) = app.reader.as_ref()
                                && let Ok(plan) = r.plan_print(PrintScope::CurrentPage)
                            {
                                app.status_message = Some(format!(
                                    "Print prepared: {} pages {:?}",
                                    plan.source_name, plan.pages
                                ));
                            }
                            cx.notify();
                        }),
                    ))
                    .child(menu_item(
                        "ctx-rdr-ocr",
                        t(lang, TextKey::OcrPdf).to_string(),
                        p,
                        cx.listener(|app, _, _, cx| {
                            app.context_menu = None;
                            if let Some(r) = app.reader.as_ref() {
                                let src = r.original_path.clone();
                                app.optimize_source = Some(src);
                                app.optimize_result_summary = None;
                                app.ocr_session = None;
                                app.ocr_selected_page = 1;
                                app.controller.screen =
                                    AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                                app.refresh_ocr_preview(cx);
                            }
                            cx.notify();
                        }),
                    ));
            }
        }

        // Full-screen transparent backdrop to dismiss on any outside click.
        let backdrop = div()
            .id("context-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _: &MouseDownEvent, _, cx| {
                    app.close_context_menu(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _: &MouseDownEvent, _, cx| {
                    app.close_context_menu(cx);
                }),
            )
            .child(card);

        Some(backdrop.into_any_element())
    }
}

fn menu_item(
    id: &'static str,
    label: String,
    p: Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(id))
        .px_3()
        .py_1()
        .cursor_pointer()
        .hover(move |s| s.bg(p.surface_hover))
        .on_click(on_click)
        .child(label)
}

fn menu_sep(p: Palette) -> impl IntoElement {
    div().my_1().h(px(1.0)).w_full().bg(p.border)
}

fn open_in_file_manager(dir: &std::path::Path) {
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
}
