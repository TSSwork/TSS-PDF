use super::{TssDesktopApp, file_label};
use crate::theme::Palette;
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use std::path::{Path, PathBuf};
use tss_checks::{DocumentChecker, OneTimeConfirmation};
use tss_core::ActionKind;
use tss_core::protection::SignedInputConfirmation;
use tss_engines::{DefaultPdfEngine, PageRef, PdfEngine};
use tss_i18n::{TextKey, t};
use tss_ui::{AppScreen, OrganizeMode};
use tss_workflows::WorkflowError;
use tss_workflows::organize::{
    compute_split_ranges, run_extract_pages, run_remove_pages, run_reorder_pages, run_split_pdf,
};

impl TssDesktopApp {
    pub(crate) fn open_organize_single(
        &mut self,
        mode: OrganizeMode,
        path: &Path,
        cx: &mut Context<Self>,
    ) {
        if self.is_busy {
            return;
        }
        self.organize_source = Some(path.to_path_buf());
        self.split_boundaries.clear();
        self.marked_pages.clear();
        self.prepared_split = None;
        self.prepared_single = None;
        self.organize_page_count = 0;
        self.reorder_plan.clear();
        self.controller.screen = AppScreen::OrganizeWorkspace(mode);
        self.load_page_count(path, None, cx);
    }

    // Only the checked snapshot goes into the parser. Preview consent doesn't
    // grant permission for subsequent split, extract, reorder or removal jobs.
    pub(super) fn load_page_count(
        &mut self,
        path: &Path,
        confirmation: Option<OneTimeConfirmation>,
        cx: &mut Context<Self>,
    ) {
        use tss_checks::OpeningDecision;
        let path = path.to_owned();
        let job_id = self.begin_job();
        self.status_message = Some(format!(
            "{} · {}",
            self.controller.label(TextKey::CheckChecking),
            file_label(&path)
        ));
        cx.notify();
        let db = self.data_dir.join("catalog.sqlite");
        let checker = DocumentChecker::new(self.scanner(), self.temp_store.clone());
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let result = bg
                .spawn(async move {
                    let mut catalog = tss_catalog::Catalog::open(&db).ok();
                    let decision = checker
                        .check_for_action(
                            catalog.as_mut(),
                            &path,
                            ActionKind::Preview,
                            confirmation.as_ref(),
                        )
                        .map_err(|e| e.to_string())?;
                    match decision {
                        OpeningDecision::Permitted { input, .. } => {
                            let pages = DefaultPdfEngine
                                .validate_pdf(&input.snapshot_path)
                                .map(|i| i.page_count)
                                .map_err(|e| e.to_string())?;
                            let plan = (1..=pages)
                                .map(|page_number| PageRef {
                                    source_index: 0,
                                    page_number,
                                })
                                .collect();
                            Ok(Ok((pages, plan)))
                        }
                        OpeningDecision::NeedsConfirmation { input, .. } => {
                            Ok(Err((path, input.identity.sha256, ActionKind::Preview)))
                        }
                        OpeningDecision::BlockedThreat { threat_name, .. } => {
                            Err(format!("Blocked · {threat_name}"))
                        }
                        OpeningDecision::RejectedUnsupported { reason, .. } => Err(reason),
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != job_id {
                    return;
                }
                app.is_busy = false;
                app.reload_catalog_state();
                app.status_message = None;
                match result {
                    Ok(Ok((pages, plan))) => {
                        app.organize_page_count = pages;
                        app.reorder_plan = plan;
                    }
                    Ok(Err(pending)) => app.pending_confirmation = Some(pending),
                    Err(error) => app.status_message = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_split(&mut self, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(src) = self.organize_source.clone() else {
            self.status_message = Some("Choose a PDF to split first.".to_string());
            return;
        };
        let label = file_label(&src);
        let bounds: Vec<usize> = self.split_boundaries.iter().copied().collect();
        let job_id = self.begin_job();
        self.busy_filename = Some(label.clone());
        self.status_message = Some(format!("Checking & splitting {label}…"));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let signed_conf = self.confirmed_signed_input.clone();
        let prot_choice = self.protected_copy_choice();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let outcome = bg
                .spawn(async move {
                    let mut cat = tss_catalog::Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let engine = DefaultPdfEngine;
                    run_split_pdf(
                        cat.as_mut(),
                        &checker,
                        &engine,
                        &temp_store,
                        &src,
                        &bounds,
                        None,
                        signed_conf.as_ref(),
                        false,
                        prot_choice.as_ref(),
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
                    Ok(split) => {
                        app.confirmed_signed_input = None;
                        app.pending_signed_confirmation = None;
                        let count = split.parts.len();
                        app.prepared_split = Some(split);
                        app.status_message = Some(format!(
                            "Prepared {count} split parts. Save individual parts or Save remaining."
                        ));
                    }
                    Err(WorkflowError::SignedInputConfirmationRequired {
                        signed_paths,
                        action,
                    }) => {
                        app.pending_signed_confirmation = Some(SignedInputConfirmation {
                            confirmed_paths: signed_paths,
                            action_label: action,
                        });
                        app.status_message = Some(
                            "Digital signature detected. Confirm creating an unsigned copy above."
                                .to_string(),
                        );
                    }
                    Err(e) => app.status_message = Some(format!("Split failed: {e}")),
                }
                app.reload_catalog_state();
                cx.notify();
            });
        })
        .detach();
    }

    fn execute_remove_or_extract(&mut self, mode: OrganizeMode, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let Some(src) = self.organize_source.clone() else {
            self.status_message = Some("Choose a PDF first.".to_string());
            return;
        };
        if !matches!(
            mode,
            OrganizeMode::Remove | OrganizeMode::Extract | OrganizeMode::Reorder
        ) {
            return;
        }
        let label = file_label(&src);
        let pages: Vec<usize> = self.marked_pages.iter().copied().collect();
        let reorder_plan = self.reorder_plan.clone();
        let job_id = self.begin_job();
        self.busy_filename = Some(label.clone());
        self.status_message = Some(format!("Checking & processing {label}…"));
        cx.notify();

        let db_path = self.data_dir.join("catalog.sqlite");
        let scanner = self.scanner();
        let temp_store = self.temp_store.clone();
        let signed_conf = self.confirmed_signed_input.clone();
        let prot_choice = self.protected_copy_choice();
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let outcome = bg
                .spawn(async move {
                    let mut cat = tss_catalog::Catalog::open(&db_path).ok();
                    let checker = DocumentChecker::new(scanner, temp_store.clone());
                    let engine = DefaultPdfEngine;
                    match mode {
                        OrganizeMode::Remove => run_remove_pages(
                            cat.as_mut(),
                            &checker,
                            &engine,
                            &temp_store,
                            &src,
                            &pages,
                            None,
                            signed_conf.as_ref(),
                        ),
                        OrganizeMode::Extract => run_extract_pages(
                            cat.as_mut(),
                            &checker,
                            &engine,
                            &temp_store,
                            &src,
                            &pages,
                            None,
                            signed_conf.as_ref(),
                            false,
                            prot_choice.as_ref(),
                        ),
                        OrganizeMode::Reorder => run_reorder_pages(
                            cat.as_mut(),
                            &checker,
                            &engine,
                            &temp_store,
                            std::slice::from_ref(&src),
                            &reorder_plan,
                            &[],
                            signed_conf.as_ref(),
                        ),
                        _ => unreachable!(),
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.active_check_id != job_id {
                    return;
                }
                app.is_busy = false;
                app.busy_filename = None;
                match outcome {
                    Ok(out) => {
                        app.confirmed_signed_input = None;
                        app.pending_signed_confirmation = None;
                        let p_count = out.page_count;
                        app.prepared_single = Some(out);
                        app.status_message =
                            Some(format!("Prepared output ({p_count} pages). Click Save As."));
                    }
                    Err(WorkflowError::SignedInputConfirmationRequired {
                        signed_paths,
                        action,
                    }) => {
                        app.pending_signed_confirmation = Some(SignedInputConfirmation {
                            confirmed_paths: signed_paths,
                            action_label: action,
                        });
                        app.status_message = Some(
                            "Digital signature detected. Confirm creating an unsigned copy above."
                                .to_string(),
                        );
                    }
                    Err(e) => app.status_message = Some(format!("Organize failed: {e}")),
                }
                app.reload_catalog_state();
                cx.notify();
            });
        })
        .detach();
    }

    fn prompt_save_single_output(&mut self, default_name: &'static str, cx: &mut Context<Self>) {
        let dir = self
            .organize_source
            .as_ref()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&self.save_folder(&dir), Some(default_name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(dest))) = rx.await {
                let _ = this.update(cx, |app, cx| {
                    if let Some(out) = app.prepared_single.as_ref() {
                        match out.save_as(&dest) {
                            Ok(()) => {
                                if let Some(parent) = dest.parent() {
                                    app.refresh_location_async(parent.to_path_buf(), cx);
                                }
                                app.status_message = Some(format!("Saved to {}", dest.display()));
                            }
                            Err(e) => app.status_message = Some(format!("Save failed: {e}")),
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn prompt_save_split_remaining(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose output folder for split PDF parts".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |app, cx| {
                    if let Some(split) = app.prepared_split.as_mut() {
                        let stem = split
                            .source_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("split")
                            .to_string();
                        let (saved, failed) = split.save_remaining(&dir, &stem);
                        app.refresh_location_async(dir.clone(), cx);
                        app.status_message = Some(format!(
                            "Saved {saved} part(s), {failed} failed in {}",
                            dir.display()
                        ));
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn render_organize_workspace(
        &self,
        mode: OrganizeMode,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let tabs = [
            (OrganizeMode::Merge, TextKey::MergePdfs),
            (OrganizeMode::Split, TextKey::SplitPdf),
            (OrganizeMode::Remove, TextKey::RemovePages),
            (OrganizeMode::Extract, TextKey::ExtractPages),
            (OrganizeMode::Reorder, TextKey::ReorderPages),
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
                    .id("org-back")
                    .px_3()
                    .py_1()
                    .rounded(px(9.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
                    .on_click(cx.listener(|app, _, _, cx| {
                        if app.is_busy {
                            app.cancel_active_check();
                        }
                        app.controller.back_to_library();
                        if let Some(s) = app.prepared_split.take() {
                            s.discard();
                        }
                        if let Some(o) = app.prepared_single.take() {
                            o.discard();
                        }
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
                    .rounded(px(14.))
                    .gap_1()
                    .children(tabs.iter().enumerate().map(|(i, (m, key))| {
                        let m = *m;
                        let sel = m == mode;
                        div()
                            .id(SharedString::from(format!("org-tab-{i}")))
                            .px_3()
                            .py_1()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(if sel { p.border } else { p.sidebar_bg })
                            .bg(if sel { p.surface } else { p.sidebar_bg })
                            .text_color(if sel { p.accent } else { p.text })
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.controller.screen = AppScreen::OrganizeWorkspace(m);
                                cx.notify();
                            }))
                            .child(t(lang, *key))
                    })),
            )
            .child(
                div()
                    .id("org-pick-files")
                    .px_3()
                    .py_1()
                    .rounded(px(9.))
                    .border_1()
                    .border_color(p.border)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.8))
                    .active(|s| s.opacity(0.62))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if mode == OrganizeMode::Merge {
                            app.prompt_add_files_for_merge(cx);
                        } else {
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
                                        app.open_organize_single(mode, &path, cx);
                                        cx.notify();
                                    });
                                }
                            })
                            .detach();
                        }
                    }))
                    .child(t(lang, TextKey::AddFiles)),
            );

        let body = match mode {
            OrganizeMode::Merge => self.render_merge_body(p, cx).into_any_element(),
            _ if self.organize_page_count == 0 => {
                let label = self
                    .organize_source
                    .as_deref()
                    .map(file_label)
                    .unwrap_or_else(|| t(lang, TextKey::AddFiles).into());
                div()
                    .id("organize-placeholder")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .p_5()
                    .gap_3()
                    .text_color(p.text_muted)
                    .child(super::art::folder_art())
                    .child(div().max_w_full().truncate().child(label))
                    .when(!self.is_busy && self.organize_source.is_some(), |d| {
                        d.children(
                            self.status_message
                                .clone()
                                .map(|m| div().max_w_full().text_color(p.text).child(m)),
                        )
                    })
                    .into_any_element()
            }
            OrganizeMode::Split => self.render_split_body(p, cx).into_any_element(),
            OrganizeMode::Remove | OrganizeMode::Extract => {
                self.render_mark_pages_body(mode, p, cx).into_any_element()
            }
            OrganizeMode::Reorder => self.render_reorder_body(p, cx).into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            .child(header)
            .children(self.render_workspace_busy_banner(p, cx))
            .children(self.render_signed_confirmation_banner(p, cx))
            .child(body)
    }

    fn render_merge_body(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let sources = self
            .controller
            .merge_session
            .as_ref()
            .map(|s| s.ordered_sources.clone())
            .unwrap_or_default();
        let has_prepared = self.controller.prepared_merge.is_some();

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("merge-cards-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(sources.is_empty().then(|| {
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_3()
                            .py_4()
                            .child(super::art::folder_art())
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_lg()
                                    .child(t(lang, TextKey::MergePdfs)),
                            )
                            .child(
                                super::library::button(
                                    "choose-merge",
                                    super::art::Icon::Add,
                                    t(lang, TextKey::AddFiles),
                                    p,
                                    true,
                                )
                                .on_click(
                                    cx.listener(|app, _, _, cx| app.prompt_add_files_for_merge(cx)),
                                ),
                            )
                    }))
                    .children(sources.iter().enumerate().map(|(i, path)| {
                        div()
                            .px_4()
                            .py_3()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(super::art::icon(super::art::Icon::File, 20., p.danger))
                                    .child(div().truncate().child(format!(
                                        "{}. {}",
                                        i + 1,
                                        file_label(path)
                                    ))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("move-up-{i}")))
                                            .px_2()
                                            .py_1()
                                            .rounded(px(9.))
                                            .border_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                app.controller.reorder_merge_move_earlier(i);
                                                cx.notify();
                                            }))
                                            .child("↑ Move earlier"),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("move-down-{i}")))
                                            .px_2()
                                            .py_1()
                                            .rounded(px(9.))
                                            .border_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                if let Some(s) =
                                                    app.controller.merge_session.as_mut()
                                                {
                                                    s.move_later(i);
                                                }
                                                cx.notify();
                                            }))
                                            .child("↓ Move later"),
                                    ),
                            )
                    }))
                    .children(self.status_message.clone().map(|msg| {
                        div()
                            .mt_2()
                            .p_3()
                            .rounded(px(10.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .child(msg)
                    }))
                    .children(self.pending_confirmation.clone().and_then(|(_, sha, act)| {
                        (act == ActionKind::MergePdfs).then(|| {
                            div()
                                .id("confirm-merge-override")
                                .mt_2()
                                .px_4()
                                .py_2()
                                .rounded(px(10.))
                                .bg(p.warning)
                                .text_color(p.accent_text)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.8))
                                .active(|s| s.opacity(0.62))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.execute_merge(
                                        Some(OneTimeConfirmation {
                                            file_sha256: sha.clone(),
                                            action: ActionKind::MergePdfs,
                                        }),
                                        cx,
                                    );
                                }))
                                .child("Continue to Merge PDFs anyway (one-time)")
                        })
                    })),
            )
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
                    .border_t_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .child(format!("{} PDFs selected", sources.len()))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                div()
                                    .id("run-merge-action")
                                    .px_4()
                                    .py_2()
                                    .rounded(px(10.))
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .when(sources.len() < 2 || self.is_busy, |d| d.opacity(0.45))
                                    .when(sources.len() >= 2 && !self.is_busy, |d| {
                                        d.cursor_pointer()
                                            .hover(|s| s.opacity(0.8))
                                            .active(|s| s.opacity(0.62))
                                            .on_click(cx.listener(|app, _, _, cx| {
                                                app.execute_merge(None, cx);
                                            }))
                                    })
                                    .child(format!(
                                        "{} ({})",
                                        t(lang, TextKey::MergePdfs),
                                        sources.len()
                                    )),
                            )
                            .children(has_prepared.then(|| {
                                div()
                                    .id("save-merge-as")
                                    .px_4()
                                    .py_2()
                                    .rounded(px(10.))
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.prompt_save_merge(cx);
                                    }))
                                    .child(t(lang, TextKey::SaveAs))
                            })),
                    ),
            )
    }

    fn render_split_body(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let bounds: Vec<usize> = self.split_boundaries.iter().copied().collect();
        let ranges_preview = compute_split_ranges(self.organize_page_count, &bounds)
            .map(|r| {
                r.iter()
                    .enumerate()
                    .map(|(i, (s, e))| format!("Part {} · pages {s}–{e}", i + 1))
                    .collect::<Vec<_>>()
                    .join("  |  ")
            })
            .unwrap_or_else(|_| {
                if self.organize_page_count < 2 {
                    "At least two pages are needed to split this file.".to_string()
                } else {
                    "Click a page boundary below to set a split point.".to_string()
                }
            });

        div()
            .id("split-body-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().text_sm().text_color(p.text_muted).child(format!(
                        "{} · {} {}",
                        self.organize_source
                            .as_ref()
                            .map(|s| file_label(s))
                            .unwrap_or_else(|| "None".to_string()),
                        self.organize_page_count,
                        if self.organize_page_count == 1 { "page" } else { "pages" }
                    )))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children((1..self.organize_page_count).map(|page| {
                        let active = self.split_boundaries.contains(&page);
                        div()
                            .id(SharedString::from(format!("split-after-{page}")))
                            .px_3()
                            .py_2()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(if active { p.accent } else { p.border })
                            .bg(if active { p.accent } else { p.surface })
                            .text_color(if active { p.accent_text } else { p.text })
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if !app.split_boundaries.remove(&page) {
                                    app.split_boundaries.insert(page);
                                }
                                cx.notify();
                            }))
                            .child(format!("Split after p.{page}"))
                    })),
            )
            .child(
                div()
                    .p_3()
                    .rounded(px(10.))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .child(ranges_preview),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("run-split-btn")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .when(bounds.is_empty() || self.is_busy, |d| d.opacity(0.45))
                            .when(!bounds.is_empty() && !self.is_busy, |d| {
                                d.cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.execute_split(cx);
                                    }))
                            })
                            .child(t(lang, TextKey::SplitPdf)),
                    )
                    .children(self.prepared_split.is_some().then(|| {
                        div()
                            .id("save-split-remaining")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.success)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.prompt_save_split_remaining(cx);
                            }))
                            .child("Save all / Save remaining")
                    })),
            )
            .children(self.prepared_split.as_ref().map(|split| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(split.parts.iter().enumerate().map(|(idx, part)| {
                        let part_num = part.part_number;
                        let range_str = format!(
                            "Part {} · pages {}–{} {}",
                            part_num,
                            part.start_page,
                            part.end_page,
                            if part.saved_to.is_some() {
                                "(Saved)"
                            } else {
                                ""
                            }
                        );
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(range_str)
                            .child(
                                div()
                                    .id(SharedString::from(format!("save-split-part-{idx}")))
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let dir = app
                                            .organize_source
                                            .as_ref()
                                            .and_then(|s| s.parent())
                                            .map(Path::to_path_buf)
                                            .unwrap_or_else(|| PathBuf::from("."));
                                        let name = format!("split-part-{part_num:02}.pdf");
                                        let rx = cx.prompt_for_new_path(
                                            &app.save_folder(&dir),
                                            Some(&name),
                                        );
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(dest))) = rx.await {
                                                let _ = this.update(cx, |app, cx| {
                                                    if let Some(sp) = app.prepared_split.as_mut() {
                                                        match sp.save_part(idx, &dest) {
                                                            Ok(()) => {
                                                                app.status_message = Some(format!(
                                                                    "Saved Part {part_num} to {}",
                                                                    dest.display()
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                app.status_message = Some(format!(
                                                                    "Save failed: {e}"
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }))
                                    .child(t(lang, TextKey::Save)),
                            )
                    }))
            }))
            .children(
                self.status_message
                    .clone()
                    .map(|m| div().text_sm().child(m)),
            )
    }

    fn render_mark_pages_body(
        &self,
        mode: OrganizeMode,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let action_lbl = match mode {
            OrganizeMode::Remove => format!(
                "{} ({})",
                t(lang, TextKey::RemovePages),
                self.marked_pages.len()
            ),
            _ => format!(
                "{} ({})",
                t(lang, TextKey::ExtractPages),
                self.marked_pages.len()
            ),
        };
        let default_name = match mode {
            OrganizeMode::Remove => "Report-removed.pdf",
            _ => "Report-extracted.pdf",
        };

        div()
            .id("mark-pages-scroll")
            .min_h_0()
            .overflow_y_scroll()
            .flex_1()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children((1..=self.organize_page_count).map(|page| {
                        let marked = self.marked_pages.contains(&page);
                        div()
                            .id(SharedString::from(format!("mark-p-{page}")))
                            .px_3()
                            .py_2()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(if marked { p.accent } else { p.border })
                            .bg(if marked { p.accent } else { p.surface })
                            .text_color(if marked { p.accent_text } else { p.text })
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if !app.marked_pages.remove(&page) {
                                    app.marked_pages.insert(page);
                                }
                                cx.notify();
                            }))
                            .child(format!("Page {page}"))
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("run-mark-action")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.execute_remove_or_extract(mode, cx);
                            }))
                            .child(action_lbl),
                    )
                    .children(self.prepared_single.is_some().then(|| {
                        div()
                            .id("save-single-org")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.success)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.prompt_save_single_output(default_name, cx);
                            }))
                            .child(t(lang, TextKey::SaveAs))
                    })),
            )
            .children(self.prepared_split.as_ref().map(|split| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(split.parts.iter().enumerate().map(|(idx, part)| {
                        let part_num = part.part_number;
                        let range_str = format!(
                            "Part {} · pages {}–{} {}",
                            part_num,
                            part.start_page,
                            part.end_page,
                            if part.saved_to.is_some() {
                                "(Saved)"
                            } else {
                                ""
                            }
                        );
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(range_str)
                            .child(
                                div()
                                    .id(SharedString::from(format!("save-split-part-{idx}")))
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let dir = app
                                            .organize_source
                                            .as_ref()
                                            .and_then(|s| s.parent())
                                            .map(Path::to_path_buf)
                                            .unwrap_or_else(|| PathBuf::from("."));
                                        let name = format!("split-part-{part_num:02}.pdf");
                                        let rx = cx.prompt_for_new_path(
                                            &app.save_folder(&dir),
                                            Some(&name),
                                        );
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(dest))) = rx.await {
                                                let _ = this.update(cx, |app, cx| {
                                                    if let Some(sp) = app.prepared_split.as_mut() {
                                                        match sp.save_part(idx, &dest) {
                                                            Ok(()) => {
                                                                app.status_message = Some(format!(
                                                                    "Saved Part {part_num} to {}",
                                                                    dest.display()
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                app.status_message = Some(format!(
                                                                    "Save failed: {e}"
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }))
                                    .child(t(lang, TextKey::Save)),
                            )
                    }))
            }))
            .children(
                self.status_message
                    .clone()
                    .map(|m| div().text_sm().child(m)),
            )
    }

    fn render_reorder_body(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        div()
            .id("reorder-scroll")
            .min_h_0()
            .overflow_y_scroll()
            .flex_1()
            .p_4()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().flex().flex_wrap().gap_2().children(
                self.reorder_plan.iter().enumerate().map(|(idx, pr)| {
                    div()
                        .px_3()
                        .py_2()
                        .rounded(px(9.))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.surface)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(format!("#{} (orig p.{})", idx + 1, pr.page_number))
                        .child(
                            div()
                                .id(SharedString::from(format!("re-left-{idx}")))
                                .px_1()
                                .border_1()
                                .border_color(p.border)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.8))
                                .active(|s| s.opacity(0.62))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if idx > 0 && idx < app.reorder_plan.len() {
                                        app.reorder_plan.swap(idx, idx - 1);
                                    }
                                    cx.notify();
                                }))
                                .child("‹"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("re-right-{idx}")))
                                .px_1()
                                .border_1()
                                .border_color(p.border)
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.8))
                                .active(|s| s.opacity(0.62))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if idx + 1 < app.reorder_plan.len() {
                                        app.reorder_plan.swap(idx, idx + 1);
                                    }
                                    cx.notify();
                                }))
                                .child("›"),
                        )
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("run-reorder-btn")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.execute_remove_or_extract(OrganizeMode::Reorder, cx);
                            }))
                            .child(t(lang, TextKey::ReorderPages)),
                    )
                    .children(self.prepared_single.is_some().then(|| {
                        div()
                            .id("save-reordered-pdf")
                            .px_4()
                            .py_2()
                            .rounded(px(10.))
                            .bg(p.success)
                            .text_color(p.accent_text)
                            .cursor_pointer()
                            .hover(|s| s.opacity(0.8))
                            .active(|s| s.opacity(0.62))
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.prompt_save_single_output("Report-reordered.pdf", cx);
                            }))
                            .child(t(lang, TextKey::SaveAs))
                    })),
            )
            .children(self.prepared_split.as_ref().map(|split| {
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(split.parts.iter().enumerate().map(|(idx, part)| {
                        let part_num = part.part_number;
                        let range_str = format!(
                            "Part {} · pages {}–{} {}",
                            part_num,
                            part.start_page,
                            part.end_page,
                            if part.saved_to.is_some() {
                                "(Saved)"
                            } else {
                                ""
                            }
                        );
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.surface)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .child(range_str)
                            .child(
                                div()
                                    .id(SharedString::from(format!("save-split-part-{idx}")))
                                    .px_3()
                                    .py_1()
                                    .rounded(px(9.))
                                    .bg(p.success)
                                    .text_color(p.accent_text)
                                    .cursor_pointer()
                                    .hover(|s| s.opacity(0.8))
                                    .active(|s| s.opacity(0.62))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let dir = app
                                            .organize_source
                                            .as_ref()
                                            .and_then(|s| s.parent())
                                            .map(Path::to_path_buf)
                                            .unwrap_or_else(|| PathBuf::from("."));
                                        let name = format!("split-part-{part_num:02}.pdf");
                                        let rx = cx.prompt_for_new_path(
                                            &app.save_folder(&dir),
                                            Some(&name),
                                        );
                                        cx.spawn(async move |this, cx| {
                                            if let Ok(Ok(Some(dest))) = rx.await {
                                                let _ = this.update(cx, |app, cx| {
                                                    if let Some(sp) = app.prepared_split.as_mut() {
                                                        match sp.save_part(idx, &dest) {
                                                            Ok(()) => {
                                                                app.status_message = Some(format!(
                                                                    "Saved Part {part_num} to {}",
                                                                    dest.display()
                                                                ));
                                                            }
                                                            Err(e) => {
                                                                app.status_message = Some(format!(
                                                                    "Save failed: {e}"
                                                                ));
                                                            }
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            }
                                        })
                                        .detach();
                                    }))
                                    .child(t(lang, TextKey::Save)),
                            )
                    }))
            }))
            .children(
                self.status_message
                    .clone()
                    .map(|m| div().text_sm().child(m)),
            )
    }
}
