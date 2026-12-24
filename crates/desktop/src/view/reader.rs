use super::TssDesktopApp;
use crate::theme::Palette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, px,
};
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OptimizeMode};
use tss_workflows::reader::PrintScope;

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
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(t(lang, TextKey::NoSearchableTextRunOcr))
                            .children(path_opt.map(|ocr_path| {
                                div()
                                    .id("reader-launch-ocr")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some(r) = app.reader.take() {
                                            r.close();
                                        }
                                        app.optimize_source = Some(ocr_path.clone());
                                        app.controller.screen =
                                            AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::RunOcr))
                            }))
                    }),
            )
    }
}
