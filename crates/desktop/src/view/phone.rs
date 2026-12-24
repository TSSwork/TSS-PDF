use super::TssDesktopApp;
use crate::theme::Palette;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, px,
};
use std::path::PathBuf;
use tss_checks::DocumentChecker;
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OrganizeMode};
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

        let staged_path = self.phone_session.as_ref().and_then(|s| match s.state() {
            PhoneSessionState::ReceivedAndStaged { staged_path, .. } => Some(staged_path),
            _ => None,
        });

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
                            )
                            .children(staged_path.clone().map(|staged| {
                                div()
                                    .id("phone-open-organize")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.open_organize_single(OrganizeMode::Split, &staged);
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::PhoneOpenInOrganize))
                            }))
                            .children(staged_path.is_some().then(|| {
                                div()
                                    .id("phone-add-library")
                                    .px_4()
                                    .py_2()
                                    .rounded_md()
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        let dir = app
                                            .sources
                                            .first()
                                            .map(|s| s.root_path.clone())
                                            .unwrap_or_else(|| PathBuf::from("."));
                                        let rx =
                                            cx.prompt_for_new_path(&dir, Some("phone-received.pdf"));
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(dest))) = rx.await {
                                                let _ = this.update(cx, |app, cx| {
                                                    let checker = DocumentChecker::new(
                                                        app.scanner(),
                                                        app.temp_store.clone(),
                                                    );
                                                    let res = app.phone_session.as_ref().map(|s| {
                                                        s.add_to_library(
                                                            Some(&mut app.catalog),
                                                            &checker,
                                                            &dest,
                                                        )
                                                    });
                                                    match res {
                                                        Some(Ok(())) => {
                                                            if let Some(parent) = dest.parent() {
                                                                let _ = app
                                                                    .controller
                                                                    .refresh_location(
                                                                        &mut app.catalog,
                                                                        parent,
                                                                    );
                                                            }
                                                            app.reload_catalog_state();
                                                            app.phone_status = Some(format!(
                                                                "Added to library: {}",
                                                                dest.display()
                                                            ));
                                                        }
                                                        Some(Err(e)) => {
                                                            app.phone_status = Some(format!(
                                                                "Cannot add to library: {e}"
                                                            ));
                                                        }
                                                        None => {}
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }))
                                    .child(t(lang, TextKey::PhoneAddToLibrary))
                            })),
                    )
                    .children(self.phone_status.clone().map(|m| div().text_sm().child(m))),
            )
    }
}
