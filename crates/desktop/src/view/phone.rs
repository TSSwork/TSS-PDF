use super::TssDesktopApp;
use crate::theme::Palette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, px,
};
use tss_i18n::{TextKey, t};
use tss_ui::AppScreen;
use tss_workflows::phone::{PhoneReceiveSession, PhoneSessionState};

impl TssDesktopApp {
    pub(crate) fn open_phone_receive_screen(&mut self) {
        if let Some(old) = self.phone_session.take() {
            old.cancel_and_cleanup();
        }
        let lang = self.controller.settings.language;
        match PhoneReceiveSession::start(
            "TSS-PDF-Desktop".to_string(),
            lang,
            300,
            50 * 1024 * 1024,
            &self.temp_store,
        ) {
            Ok(session) => {
                self.phone_status = Some("Waiting for one PDF from phone browser...".to_string());
                self.phone_session = Some(session);
            }
            Err(e) => {
                self.phone_status = Some(format!(
                    "Wireless receiving unavailable ({e}). Use cable or local import."
                ));
            }
        }
        self.controller.screen = AppScreen::PhoneReceive;
    }

    pub(crate) fn render_phone_receive(
        &self,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let qr_info = self
            .phone_session
            .as_ref()
            .map(|s| {
                format!(
                    "Computer: {} · Session URL: {} · Expires: {}",
                    s.computer_name,
                    s.qr_url(None),
                    s.expires_at.format("%H:%M:%S UTC")
                )
            })
            .unwrap_or_else(|| "No active receiver session.".to_string());

        let state_label = self
            .phone_session
            .as_ref()
            .map(|s| match s.state() {
                PhoneSessionState::WaitingForUpload => "Waiting for phone upload".to_string(),
                PhoneSessionState::ReceivedAndStaged {
                    display_filename,
                    size_bytes,
                    ..
                } => format!(
                    "Received: {display_filename} ({} KB) — ready for Document Checks",
                    size_bytes.div_ceil(1024)
                ),
                PhoneSessionState::Cancelled => "Cancelled".to_string(),
                PhoneSessionState::Expired => "Expired".to_string(),
            })
            .unwrap_or_else(|| "Inactive".to_string());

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
                            .id("phone-back")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(s) = app.phone_session.take() {
                                    s.cancel_and_cleanup();
                                }
                                app.controller.screen = AppScreen::Library;
                                cx.notify();
                            }))
                            .child(format!("‹ {}", t(lang, TextKey::BackToLibrary))),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(t(lang, TextKey::ReceiveFromPhone)),
                    )
                    .child(
                        div()
                            .id("phone-new-qr")
                            .px_3()
                            .py_1()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.open_phone_receive_screen();
                                cx.notify();
                            }))
                            .child("New QR session"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .p_4()
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child(qr_info),
                    )
                    .child(
                        div()
                            .p_4()
                            .rounded_md()
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child(state_label),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(p.text_muted)
                            .child(
                                "Both devices need an approved local network route and trusted HTTPS connection. If the phone cannot connect, use cable or local import below.",
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                div()
                                    .id("phone-cable-fallback")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        if let Some(s) = app.phone_session.take() {
                                            s.cancel_and_cleanup();
                                        }
                                        app.prompt_add_files_for_merge(cx);
                                    }))
                                    .child(t(lang, TextKey::PhoneUseCableOrLocalImport)),
                            ),
                    )
                    .children(self.phone_status.clone().map(|m| div().text_sm().child(m))),
            )
    }
}
