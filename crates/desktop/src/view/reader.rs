use super::TssDesktopApp;
use super::context_menu::ContextMenuTarget;
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::{
    ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ObjectFit, ParentElement, StatefulInteractiveElement, Styled, StyledImage, div, img, px,
};
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OptimizeMode};
use tss_workflows::reader::{FindResult, PrintScope};

impl TssDesktopApp {
    pub(crate) fn render_reader(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let (title, path_opt, page, total, zoom, text, searchable) = match &self.reader {
            Some(r) => (
                r.original_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default(),
                Some(r.original_path.clone()),
                r.current_page,
                r.page_count,
                r.zoom_percent,
                r.copy_page_text(r.current_page).unwrap_or("").to_string(),
                r.has_searchable_text(),
            ),
            None => (String::new(), None, 1, 1, 100, String::new(), true),
        };

        let find_status = if self.reader_find_query.is_empty() {
            format!("{} (type to search)", t(lang, TextKey::FindInDocument))
        } else if let Some(r) = self.reader.as_ref() {
            match r.find(&self.reader_find_query) {
                FindResult::Matches(m) => {
                    let idx = self.reader_find_index % m.len();
                    format!(
                        "'{}' · Match {} of {} (p.{})",
                        self.reader_find_query,
                        idx + 1,
                        m.len(),
                        m[idx].page
                    )
                }
                FindResult::NoMatches => {
                    format!(
                        "'{}' · {}",
                        self.reader_find_query,
                        t(lang, TextKey::NoMatchesFound)
                    )
                }
                FindResult::ImageOnlySuggestOcr => {
                    t(lang, TextKey::NoSearchableTextRunOcr).to_string()
                }
            }
        } else {
            String::new()
        };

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
                            .id("reader-back")
                            .px_3()
                            .py_1()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(r) = app.reader.take() {
                                    r.close();
                                }
                                if let Some(d) = app.reader_preview_dir.take() {
                                    d.cleanup();
                                }
                                app.reader_preview_png = None;
                                app.reader_find_query.clear();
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
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .max_w(px(190.))
                                    .truncate()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .id("reader-find-next")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .bg(p.bg)
                                    .text_xs()
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut()
                                            && !app.reader_find_query.is_empty()
                                            && let FindResult::Matches(m) =
                                                r.find(&app.reader_find_query)
                                        {
                                            app.reader_find_index =
                                                (app.reader_find_index + 1) % m.len();
                                            let target_page = m[app.reader_find_index].page;
                                            r.go_to_page(target_page);
                                            app.refresh_reader_preview(cx);
                                        }
                                        cx.notify();
                                    }))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(super::art::icon(
                                        super::art::Icon::Search,
                                        16.,
                                        p.text_muted,
                                    ))
                                    .child(div().max_w(px(222.)).truncate().child(find_status)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("reader-zoom-out")
                                    .px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded(px(9.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut() {
                                            let z = r.zoom_percent.saturating_sub(25);
                                            r.set_zoom(z);
                                        }
                                        app.refresh_reader_preview(cx);
                                        cx.notify();
                                    }))
                                    .child("−"),
                            )
                            .child(div().text_xs().child(format!("{zoom}%")))
                            .child(
                                div()
                                    .id("reader-zoom-in")
                                    .px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded(px(9.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut() {
                                            let z = r.zoom_percent.saturating_add(25);
                                            r.set_zoom(z);
                                        }
                                        app.refresh_reader_preview(cx);
                                        cx.notify();
                                    }))
                                    .child("+"),
                            )
                            .child(
                                div()
                                    .id("reader-prev")
                                    .px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded(px(9.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut() {
                                            let prev = r.current_page.saturating_sub(1).max(1);
                                            r.go_to_page(prev);
                                        }
                                        app.refresh_reader_preview(cx);
                                        cx.notify();
                                    }))
                                    .child(super::art::icon(super::art::Icon::Left, 17., p.text)),
                            )
                            .child(div().px_2().py_1().child(format!("{page} / {total}")))
                            .child(
                                div()
                                    .id("reader-next")
                                    .px_2()
                                    .py_1()
                                    .border_1()
                                    .border_color(p.border)
                                    .rounded(px(9.))
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_mut() {
                                            let next = (r.current_page + 1).min(r.page_count);
                                            r.go_to_page(next);
                                        }
                                        app.refresh_reader_preview(cx);
                                        cx.notify();
                                    }))
                                    .child(super::art::icon(super::art::Icon::Right, 17., p.text)),
                            )
                            .child(
                                div()
                                    .id("reader-print")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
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
                            )
                            .child(
                                div()
                                    .id("reader-print-all")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(r) = app.reader.as_ref()
                                            && let Ok(plan) = r.plan_print(PrintScope::AllPages)
                                        {
                                            app.status_message = Some(format!(
                                                "Print all pages prepared: {} ({} pages)",
                                                plan.source_name,
                                                plan.pages.len()
                                            ));
                                        }
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::PrintAllPages)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("reader-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .when(self.viewport_width < 900., |d| d.flex_col())
                    .gap_4()
                    .child(
                        div()
                            .id("reader-page-scroll")
                            .flex_1()
                            .min_w_0()
                            .min_h(px(220.))
                            .overflow_scroll()
                            .p_4()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .items_start()
                            .justify_start()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(|app, event: &MouseDownEvent, _, cx| {
                                    app.open_context_menu(
                                        event.position,
                                        ContextMenuTarget::ReaderPage,
                                        cx,
                                    );
                                }),
                            )
                            .child(if let Some(png) = self.reader_preview_png.clone() {
                                let scaled_w = px((self.viewport_width
                                    - if self.viewport_width < 900. {
                                        86.
                                    } else {
                                        412.
                                    })
                                .clamp(160., 780.)
                                    * (zoom as f32 / 100.0));
                                img(png)
                                    .w(scaled_w)
                                    .flex_none()
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element()
                            } else {
                                div()
                                    .text_sm()
                                    .text_color(p.text_muted)
                                    .child("Page preview rendered via pdftoppm when available.")
                                    .into_any_element()
                            }),
                    )
                    .child(
                        div()
                            .w(px(if self.viewport_width < 900. {
                                self.viewport_width - 48.
                            } else {
                                310.
                            }))
                            .flex_none()
                            .p_4()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(if searchable { p.border } else { p.warning })
                            .bg(p.surface)
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(format!("Page {page} Text")),
                            )
                            .child(if searchable {
                                let copy_text = text.clone();
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("reader-copy-text")
                                            .px_3()
                                            .py_1()
                                            .rounded(px(9.))
                                            .border_1()
                                            .border_color(p.border)
                                            .bg(p.bg)
                                            .text_xs()
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    copy_text.clone(),
                                                ));
                                                app.status_message = Some(
                                                    "Copied page text to clipboard.".to_string(),
                                                );
                                                cx.notify();
                                            }))
                                            .child("Copy page text"),
                                    )
                                    .child(div().text_sm().child(text))
                                    .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_3()
                                    .child(t(lang, TextKey::NoSearchableTextRunOcr))
                                    .children(path_opt.map(|ocr_path| {
                                        div()
                                            .id("reader-launch-ocr")
                                            .px_4()
                                            .py_2()
                                            .rounded(px(10.))
                                            .bg(p.accent)
                                            .text_color(p.accent_text)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                if let Some(r) = app.reader.take() {
                                                    r.close();
                                                }
                                                app.set_optimize_source(Some(ocr_path.clone()));
                                                app.controller.screen =
                                                    AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                                                cx.notify();
                                            }))
                                            .child(t(lang, TextKey::RunOcr))
                                    }))
                                    .into_any_element()
                            }),
                    ),
            )
    }
}
