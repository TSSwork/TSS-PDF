use super::TssDesktopApp;
use crate::theme::Palette;
use gpui::{
    ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};
use std::path::PathBuf;
use tss_checks::{DocumentChecker, OpeningDecision};
use tss_core::{ActionKind, atomic_commit_file};
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OrganizeMode};
use tss_workflows::phone::{PhoneReceiveSession, PhoneSessionState};

impl TssDesktopApp {
    pub(crate) fn open_phone_receive_screen(&mut self, cx: &mut Context<Self>) {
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
                self.phone_status =
                    Some("Listening on local receiver — waiting for one PDF...".to_string());
                if let Ok(acceptor) = session.start_background_acceptor() {
                    let bg = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        let final_state = bg.spawn(async move { acceptor.run_until_done() }).await;
                        let _ = this.update(cx, |app, cx| {
                            match final_state {
                                PhoneSessionState::ReceivedAndStaged {
                                    display_filename,
                                    size_bytes,
                                    ..
                                } => {
                                    app.phone_status = Some(format!(
                                        "Received {display_filename} ({} KB). Choose Add to library or Open in Organize PDF.",
                                        size_bytes.div_ceil(1024)
                                    ));
                                }
                                PhoneSessionState::Expired => {
                                    app.phone_status = Some(
                                        "Session expired. Click New QR session to start again."
                                            .to_string(),
                                    );
                                }
                                _ => {}
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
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
                    .flex_none().min_h(px(54.)).py_2().flex_wrap().gap_2()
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
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer().hover(|s|s.opacity(0.8)).active(|s|s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(s) = app.phone_session.take() {
                                    s.cancel_and_cleanup();
                                }
                                app.controller.screen = AppScreen::Library;
                                cx.notify();
                            }))
                            .flex().items_center().gap_1().child(super::art::icon(super::art::Icon::Left,16.,p.text_muted)).child(t(lang, TextKey::BackToLibrary)),
                    )
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(t(lang, TextKey::ReceiveFromPhone)),
                    )
                    .child(
                        div()
                            .id("phone-new-qr")
                            .px_3()
                            .py_1()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer().hover(|s|s.opacity(0.8)).active(|s|s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.open_phone_receive_screen(cx);
                                cx.notify();
                            }))
                            .child("New QR session"),
                    ),
            )
            .children(self.render_workspace_busy_banner(p, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("phone-body-scroll")
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .p_4()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex().flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(qr_info)
                            .children(self.phone_session.as_ref().map(|s| {
                                let url = s.qr_url(None);
                                div()
                                    .id("phone-copy-url")
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer().hover(|s|s.opacity(0.8)).active(|s|s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            url.clone(),
                                        ));
                                        app.phone_status =
                                            Some(format!("Copied receiver URL: {url}"));
                                        cx.notify();
                                    }))
                                    .child("Copy URL")
                            })),
                    )
                    .child(
                        div()
                            .p_4()
                            .rounded(px(10.))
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
                            .flex().flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("phone-cable-fallback")
                                    .px_4()
                                    .py_2()
                                    .rounded(px(10.))
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .cursor_pointer().hover(|s|s.opacity(0.8)).active(|s|s.opacity(0.62))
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
                                    .rounded(px(10.))
                                    .bg(p.surface)
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer().hover(|s|s.opacity(0.8)).active(|s|s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.open_organize_single(OrganizeMode::Split, &staged, cx);
                                        cx.notify();
                                    }))
                                    .child(t(lang, TextKey::PhoneOpenInOrganize))
                            }))
                            .children(staged_path.map(|staged| {
                                div()
                                    .id("phone-add-library")
                                    .px_4()
                                    .py_2()
                                    .rounded(px(10.))
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer().hover(|s|s.opacity(0.8)).active(|s|s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if app.is_busy {
                                            return;
                                        }
                                        let dir = app
                                            .sources
                                            .first()
                                            .map(|s| s.root_path.clone())
                                            .unwrap_or_else(|| PathBuf::from("."));
                                        let staged_clone = staged.clone();
                                        let rx =
                                            cx.prompt_for_new_path(&app.save_folder(&dir), Some("phone-received.pdf"));
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(dest))) = rx.await {
                                                let setup = this.update(cx, |app, cx| {
                                                    app.is_busy = true;
                                                    app.busy_filename =
                                                        Some("phone-received.pdf".to_string());
                                                    app.phone_status = Some(
                                                        "Running Document Checks before adding to library..."
                                                            .to_string(),
                                                    );
                                                    cx.notify();
                                                    (
                                                        app.data_dir.join("catalog.sqlite"),
                                                        app.scanner(),
                                                        app.temp_store.clone(),
                                                        cx.background_executor().clone(),
                                                    )
                                                });
                                                if let Ok((db_path, scanner, temp_store, bg)) =
                                                    setup
                                                {
                                                    let dest_clone = dest.clone();
                                                    let res = bg
                                                        .spawn(async move {
                                                            let mut cat =
                                                                tss_catalog::Catalog::open(&db_path)
                                                                    .ok();
                                                            let checker = DocumentChecker::new(
                                                                scanner,
                                                                temp_store,
                                                            );
                                                            let decision = checker
                                                                .check_for_action(
                                                                    cat.as_mut(),
                                                                    &staged_clone,
                                                                    ActionKind::AddToLibrary,
                                                                    None,
                                                                )
                                                                .map_err(|e| e.to_string())?;
                                                            match decision {
                                                                OpeningDecision::Permitted {
                                                                    input,
                                                                    opened_without_completed_check:
                                                                        false,
                                                                    ..
                                                                } => atomic_commit_file(
                                                                    &input.snapshot_path,
                                                                    &dest_clone,
                                                                    &[],
                                                                )
                                                                .map_err(|e| e.to_string()),
                                                                OpeningDecision::BlockedThreat {
                                                                    threat_name,
                                                                    ..
                                                                } => Err(format!(
                                                                    "BLOCKED: Threat '{threat_name}' detected."
                                                                )),
                                                                OpeningDecision::NeedsConfirmation {
                                                                    detail,
                                                                    ..
                                                                } => Err(format!(
                                                                    "Cannot add to library: check incomplete ({detail})."
                                                                )),
                                                                OpeningDecision::RejectedUnsupported {
                                                                    reason,
                                                                    ..
                                                                } => Err(format!(
                                                                    "Unsupported file: {reason}"
                                                                )),
                                                                OpeningDecision::Permitted { .. } => {
                                                                    Err(
                                                                        "Add to library requires a completed eligible check."
                                                                            .to_string(),
                                                                    )
                                                                }
                                                            }
                                                        })
                                                        .await;
                                                    let _ = this.update(cx, |app, cx| {
                                                        app.is_busy = false;
                                                        app.busy_filename = None;
                                                        match res {
                                                            Ok(()) => {
                                                                if let Some(parent) = dest.parent()
                                                                {
                                                                    app.refresh_location_async(
                                                                        parent.to_path_buf(),
                                                                        cx,
                                                                    );
                                                                }
                                                                app.phone_status = Some(format!(
                                                                    "Added to library: {}",
                                                                    dest.display()
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                app.phone_status = Some(format!(
                                                                    "Cannot add to library: {e}"
                                                                ));
                                                            }
                                                        }
                                                        cx.notify();
                                                    });
                                                }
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
