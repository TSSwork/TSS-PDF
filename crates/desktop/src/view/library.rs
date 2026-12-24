use super::art::*;
use super::*;
use gpui::{
    Animation, AnimationExt, AnyElement, FontWeight, UniformListScrollHandle,
    prelude::FluentBuilder, rgba, uniform_list,
};
use std::time::Duration;
use tss_ui::LibraryContext;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) enum Scope {
    #[default]
    All,
    Folder(PathBuf),
    Format(DocumentFormat),
    Tag(String),
}

impl Scope {
    fn title(&self, lang: Language) -> String {
        match self {
            Self::All => t(lang, TextKey::AllFiles).into(),
            Self::Folder(path) => file_label(path),
            Self::Format(fmt) => fmt.display_name().to_string(),
            Self::Tag(tag) => tag.clone(),
        }
    }
    fn includes(&self, doc: &DocumentRecord) -> bool {
        match self {
            Self::All => true,
            Self::Folder(folder) => doc.path.starts_with(folder),
            Self::Format(fmt) => doc.format == *fmt,
            Self::Tag(tag) => doc.tags.contains(tag),
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Filter {
    scope: Scope,
    search: String,
    sort: SortColumn,
    ascending: bool,
}

pub(super) struct LibraryTab {
    filter: Filter,
    pub view: LibraryViewMode,
    pub scroll: UniformListScrollHandle,
    selection: LibraryContext,
}

impl LibraryTab {
    pub fn new(view: LibraryViewMode) -> Self {
        Self {
            filter: Filter {
                scope: Scope::All,
                search: String::new(),
                sort: SortColumn::Name,
                ascending: true,
            },
            view,
            scroll: UniformListScrollHandle::new(),
            selection: LibraryContext::default(),
        }
    }
    pub fn query(&mut self) -> &mut String {
        &mut self.filter.search
    }
    pub fn forget(&mut self, folder: &Path) {
        if matches!(&self.filter.scope, Scope::Folder(path) if path == folder) {
            self.filter.scope = Scope::All;
        }
    }
}

#[derive(Default)]
pub(super) struct VisibleFiles {
    filter: Option<Filter>,
    pub rows: Vec<usize>,
}

impl VisibleFiles {
    fn refresh(&mut self, documents: &[DocumentRecord], filter: &Filter) {
        if self.filter.as_ref() == Some(filter) {
            return;
        }
        let query = filter.search.trim().to_lowercase();
        self.rows = documents
            .iter()
            .enumerate()
            .filter(|(_, doc)| {
                filter.scope.includes(doc)
                    && (query.is_empty() || doc.name.to_lowercase().contains(&query))
            })
            .map(|(idx, _)| idx)
            .collect();
        match filter.sort {
            SortColumn::Name => self
                .rows
                .sort_by_cached_key(|&i| documents[i].name.to_lowercase()),
            SortColumn::Size => self.rows.sort_by_key(|&i| documents[i].size_bytes),
            SortColumn::Modified => self.rows.sort_by_key(|&i| documents[i].modified_epoch_secs),
        }
        if !filter.ascending {
            self.rows.reverse();
        }
        self.filter = Some(filter.clone());
    }
}

#[derive(Clone, Copy)]
struct Layout {
    narrow: bool,
    sidebar: bool,
    inspector: bool,
    content: f32,
}

impl Layout {
    fn new(width: f32, collapsed: bool, details: bool) -> Self {
        let narrow = width < 830.;
        let sidebar = !narrow && !collapsed;
        let inspector = width >= 1200. && details;
        let content = width - if sidebar { 216. } else { 0. } - if inspector { 280. } else { 0. };
        let content = if narrow { content } else { content - 16. };
        Self {
            narrow,
            sidebar,
            inspector,
            content,
        }
    }

    fn columns(self, mode: LibraryViewMode) -> usize {
        if mode == LibraryViewMode::List {
            1
        } else {
            ((self.content - 24.) / 145.).floor().max(1.) as usize
        }
    }
}

pub(super) fn button(
    id: &'static str,
    glyph: Icon,
    label: impl Into<String>,
    p: Palette,
    primary: bool,
) -> gpui::Stateful<gpui::Div> {
    let label = label.into();
    let fg = if primary { p.accent_text } else { p.text };
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(10.))
        .px_2()
        .min_h(px(32.))
        .text_color(fg)
        .cursor_pointer()
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |d| d.bg(p.accent))
        .hover(move |s| {
            if primary {
                s.opacity(0.88)
            } else {
                s.bg(p.surface_hover)
            }
        })
        .active(|s| s.opacity(0.65))
        .child(icon(glyph, 18., fg))
        .when(!label.is_empty(), |d| d.child(label))
}

fn heading(text: &'static str, p: Palette) -> gpui::Div {
    div()
        .mt_4()
        .mb_1()
        .px_2()
        .text_xs()
        .text_color(p.text_muted)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1048576 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    }
}

impl TssDesktopApp {
    fn select_scope(&mut self, scope: Scope) {
        self.tab.filter.scope = scope;
        self.tab.filter.search.clear();
        self.tab.scroll = UniformListScrollHandle::new();
        self.controller.library.active_row = None;
        self.sidebar_drawer = false;
        self.search_focused = false;
    }

    pub(super) fn switch_tab(&mut self, index: usize) {
        if index == self.current_tab {
            return;
        }
        self.tab.selection = std::mem::take(&mut self.controller.library);
        std::mem::swap(&mut self.tab, &mut self.tabs[index]);
        self.tabs.swap(self.current_tab, index);
        self.current_tab = index;
        self.controller.library = std::mem::take(&mut self.tab.selection);
        self.search_focused = false;
        self.status_message = None;
    }

    pub(super) fn new_tab(&mut self) {
        self.tabs.push(LibraryTab::new(self.tab.view));
        self.switch_tab(self.tabs.len() - 1);
    }

    pub(super) fn close_tab(&mut self, i: usize) {
        if self.tabs.len() == 1 {
            return;
        }
        if i == self.current_tab {
            self.switch_tab(if i > 0 { i - 1 } else { 1 });
        }
        self.tabs.remove(i);
        if i < self.current_tab {
            self.current_tab -= 1;
        }
    }

    pub(super) fn navigate_rows(&mut self, forward: bool) {
        self.visible
            .refresh(&self.controller.documents, &self.tab.filter);
        let rows = &self.visible.rows;
        if rows.is_empty() {
            return;
        }
        let docs = &self.controller.documents;
        let selected = self
            .controller
            .library
            .active_row
            .as_ref()
            .and_then(|path| rows.iter().position(|&i| docs[i].path == *path));
        let next = selected.map_or(0, |i| {
            if forward {
                (i + self.columns).min(rows.len() - 1)
            } else {
                i.saturating_sub(self.columns)
            }
        });
        self.controller.library.active_row = Some(docs[rows[next]].path.clone());
        self.tab
            .scroll
            .scroll_to_item(next / self.columns, gpui::ScrollStrategy::Top);
    }

    fn scope_row(
        &self,
        scope: Scope,
        glyph: AnyElement,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let label = scope.title(self.controller.settings.language);
        let selected = self.tab.filter.scope == scope;
        let mut row = div()
            .id(SharedString::from(format!("scope-{scope:?}")))
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px_2()
            .min_h(px(32.))
            .rounded(px(10.))
            .cursor_pointer()
            .when(selected, |d| {
                d.bg(p.surface)
                    .text_color(p.text)
                    .font_weight(FontWeight::SEMIBOLD)
            })
            .when(!selected, |d| d.hover(move |s| s.bg(p.surface_hover)))
            .child(glyph)
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(selected, |d| {
                d.child(
                    div()
                        .size(px(12.))
                        .rounded_full()
                        .bg(p.lime)
                        .border_1()
                        .border_color(rgb(0x9fb943)),
                )
            });
        if let Scope::Folder(folder) = &scope {
            let folder = folder.clone();
            let more = folder.clone();
            row = row
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                        app.open_context_menu(
                            e.position,
                            ContextMenuTarget::Location(folder.clone()),
                            cx,
                        );
                    }),
                )
                .child(
                    div()
                        .id("location-options")
                        .p_1()
                        .rounded_md()
                        .hover(move |s| s.bg(p.surface))
                        .on_click(cx.listener(move |app, e: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            app.open_context_menu(
                                e.position(),
                                ContextMenuTarget::Location(more.clone()),
                                cx,
                            );
                        }))
                        .child(icon(Icon::More, 16., p.text_muted)),
                );
        }
        row.on_click(cx.listener(move |app, _, _, cx| {
            app.select_scope(scope.clone());
            cx.notify();
        }))
    }

    fn sidebar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let mut nav = div()
            .id("locations")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .child(self.scope_row(
                Scope::All,
                icon(Icon::Library, 18., p.accent).into_any_element(),
                p,
                cx,
            ))
            .child(heading(t(lang, TextKey::Locations), p));
        for source in &self.sources {
            nav = nav.child(
                self.scope_row(
                    Scope::Folder(source.root_path.clone()),
                    icon(
                        if source.is_pin {
                            Icon::Pin
                        } else {
                            Icon::Folder
                        },
                        18.,
                        p.accent,
                    )
                    .into_any_element(),
                    p,
                    cx,
                ),
            );
        }
        nav = nav
            .child(
                button(
                    "add-location",
                    Icon::PlusFolder,
                    t(lang, TextKey::AddLocation),
                    p,
                    false,
                )
                .justify_start()
                .text_color(p.accent)
                .on_click(cx.listener(|app, _, _, cx| {
                    app.sidebar_drawer = false;
                    app.prompt_add_location(cx);
                })),
            )
            .child(heading(t(lang, TextKey::FileTypes), p));
        let mut formats: Vec<_> = self
            .controller
            .settings
            .discovered_formats
            .iter()
            .copied()
            .collect();
        formats.sort_by_key(|fmt| fmt.display_name());
        for fmt in formats {
            nav = nav.child(self.scope_row(
                Scope::Format(fmt),
                file_glyph(fmt, p).into_any_element(),
                p,
                cx,
            ));
        }
        if self.controller.settings.discovered_formats.len() <= 1 {
            nav = nav.child(
                button("more-types", Icon::Add, "Office, JPG & HTML", p, false)
                    .justify_start()
                    .text_xs()
                    .on_click(cx.listener(|app, _, _, cx| app.enable_all_discovered_formats(cx))),
            );
        }
        nav = nav.child(heading(t(lang, TextKey::Tags), p));
        for (name, color) in SIX_TAGS {
            let dot = div()
                .w(px(18.))
                .flex()
                .justify_center()
                .child(div().size(px(10.)).rounded_full().bg(rgb(color)));
            nav = nav.child(self.scope_row(Scope::Tag(name.into()), dot.into_any_element(), p, cx));
        }
        div()
            .w(px(216.))
            .h_full()
            .flex_none()
            .bg(p.sidebar_bg)
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(76.))
                    .flex_none()
                    .px_5()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(mark(p))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("TSS PDF"),
                    ),
            )
            .child(nav)
            .child(
                div().p_3().border_t_1().border_color(p.border).child(
                    button(
                        "settings",
                        Icon::Settings,
                        t(lang, TextKey::Settings),
                        p,
                        false,
                    )
                    .justify_start()
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.sidebar_drawer = false;
                        app.controller.screen =
                            AppScreen::Settings(SettingsCategory::GeneralAppearance);
                        cx.notify();
                    })),
                ),
            )
    }

    fn toolbar(&self, layout: Layout, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let search = &self.tab.filter.search;
        let mut views = div()
            .flex()
            .items_center()
            .p_1()
            .rounded(px(12.))
            .bg(p.sidebar_bg);
        for (mode, id, glyph) in [
            (LibraryViewMode::List, "list", Icon::List),
            (LibraryViewMode::Grid, "grid", Icon::Grid),
        ] {
            views = views.child(
                button(id, glyph, "", p, false)
                    .min_h(px(28.))
                    .rounded_md()
                    .when(self.tab.view == mode, |d| d.bg(p.surface).shadow_sm())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.tab.view = mode;
                        app.tab.scroll = UniformListScrollHandle::new();
                        cx.notify();
                    })),
            );
        }
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .px_3()
            .py_3()
            .flex_none()
            .child(
                button("sidebar", Icon::Sidebar, "", p, false).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if layout.narrow {
                            app.sidebar_drawer = true;
                            app.controller.details_drawer_open = false;
                        } else {
                            app.sidebar_collapsed = !app.sidebar_collapsed;
                        }
                        cx.notify();
                    },
                )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(80.))
                    .truncate()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tab.filter.scope.title(lang)),
            )
            .child(
                div()
                    .id("search")
                    .w(px((layout.content * 0.28).clamp(125., 300.)))
                    .min_h(px(36.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .rounded(px(12.))
                    .bg(p.bg)
                    .border_1()
                    .border_color(if self.search_focused { p.ink } else { p.bg })
                    .cursor_text()
                    .on_click(cx.listener(|app, _, w, cx| {
                        app.search_focused = true;
                        app.focus_handle.focus(w, cx);
                        cx.notify();
                    }))
                    .child(icon(Icon::Search, 16., p.text_muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if search.is_empty() {
                                p.text_muted
                            } else {
                                p.text
                            })
                            .child(if self.search_focused {
                                format!("{search}│")
                            } else if search.is_empty() {
                                "Search".into()
                            } else {
                                search.clone()
                            }),
                    )
                    .when(!search.is_empty(), |d| {
                        d.child(
                            div()
                                .id("clear-search")
                                .cursor_pointer()
                                .child(icon(Icon::Close, 14., p.text_muted))
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.tab.query().clear();
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(views)
            .child(
                button("new-tab", Icon::Tabs, "", p, false).on_click(cx.listener(
                    |app, _, _, cx| {
                        app.new_tab();
                        cx.notify();
                    },
                )),
            )
            .child(
                button("details", Icon::Inspector, "", p, false)
                    .when(self.controller.details_drawer_open, |d| d.bg(p.bg))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.controller.details_drawer_open = !app.controller.details_drawer_open;
                        cx.notify();
                    })),
            );
        let mut tabs = div()
            .id("tab-strip")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .flex()
            .gap_1();
        for (i, tab) in self.tabs.iter().enumerate() {
            let active = i == self.current_tab;
            let title = if active { &self.tab } else { tab }
                .filter
                .scope
                .title(lang);
            tabs = tabs.child(
                div()
                    .id(("tab", i))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .h(px(32.))
                    .rounded_md()
                    .cursor_pointer()
                    .when(active, |d| d.bg(p.surface).shadow_sm())
                    .hover(move |s| s.bg(p.surface))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.switch_tab(i);
                        cx.notify();
                    }))
                    .child(icon(Icon::Folder, 16., p.accent))
                    .child(div().max_w(px(134.)).truncate().child(title))
                    .when(self.tabs.len() > 1, |d| {
                        d.child(
                            div()
                                .id(("close-tab", i))
                                .rounded_md()
                                .hover(move |s| s.bg(p.surface_hover))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.close_tab(i);
                                    cx.notify();
                                }))
                                .child(icon(Icon::Close, 14., p.text_muted)),
                        )
                    }),
            );
        }
        div()
            .flex_none()
            .child(header)
            .when(self.tabs.len() > 1, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .bg(p.bg)
                        .mx_3()
                        .rounded(px(12.))
                        .p_1()
                        .child(tabs),
                )
            })
    }

    pub(super) fn open_selected_merge(&mut self) {
        let mut remaining = self.controller.checked_set();
        if remaining.len() < 2
            || remaining
                .iter()
                .any(|f| DocumentFormat::from_extension(f) != Some(DocumentFormat::Pdf))
        {
            self.status_message = Some("Select at least two PDF files to merge.".into());
            return;
        }
        let mut paths: Vec<_> = self
            .visible
            .rows
            .iter()
            .map(|&i| &self.controller.documents[i].path)
            .filter(|path| remaining.remove(path))
            .cloned()
            .collect();
        paths.extend(
            self.controller
                .library
                .checked_files
                .iter()
                .filter(|path| remaining.contains(path))
                .cloned(),
        );
        self.controller.open_merge_from_tools_launcher(paths);
    }

    fn actions(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let checked = self.controller.library.checked_files.len();
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(p.border)
            .child(
                button("add-files", Icon::Add, t(lang, TextKey::AddFiles), p, true)
                    .px_3()
                    .on_click(cx.listener(|app, _, _, cx| app.prompt_library_files(cx))),
            )
            .child(
                button(
                    "organize",
                    Icon::Organize,
                    t(
                        lang,
                        if checked >= 2 {
                            TextKey::MergePdfs
                        } else {
                            TextKey::OrganizePdf
                        },
                    ),
                    p,
                    false,
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    if app.controller.library.checked_files.len() >= 2 {
                        app.open_selected_merge();
                    } else if let Some(path) = app.active_or_first_checked_file() {
                        app.open_organize_single(OrganizeMode::Split, &path, cx);
                    } else {
                        app.controller.open_merge_from_tools_launcher(vec![]);
                    }
                    cx.notify();
                })),
            )
            .child(
                button("optimize", Icon::Scan, t(lang, TextKey::OcrPdf), p, false).on_click(
                    cx.listener(|app, _, _, cx| {
                        app.set_optimize_source(app.active_or_first_checked_file());
                        app.controller.screen = AppScreen::OptimizeWorkspace(OptimizeMode::Ocr);
                        cx.notify();
                    }),
                ),
            )
            .child(
                button(
                    "convert",
                    Icon::Convert,
                    t(
                        lang,
                        if self.active_or_first_checked_file().is_some_and(|f| {
                            DocumentFormat::from_extension(&f) == Some(DocumentFormat::Pdf)
                        }) {
                            TextKey::ConvertFromPdf
                        } else {
                            TextKey::ConvertToPdf
                        },
                    ),
                    p,
                    false,
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    if let Some(path) = app.active_or_first_checked_file() {
                        app.open_convert_for_path(&path);
                    } else {
                        app.convert_inputs.clear();
                        app.convert_result_summary = None;
                        app.convert_prepared_file = None;
                        app.controller.screen =
                            AppScreen::ConvertWorkspace(ConvertRoute::WordToPdf);
                    }
                    cx.notify();
                })),
            )
            .when(self.controller.settings.show_receive_from_phone, |d| {
                d.child(
                    button(
                        "phone",
                        Icon::Phone,
                        t(lang, TextKey::ReceiveFromPhone),
                        p,
                        false,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.open_phone_receive_screen(cx);
                        cx.notify();
                    })),
                )
            })
    }

    fn prompt_library_files(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(self.controller.label(TextKey::AddFiles).into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(first) = paths.first().cloned()
            {
                let _ = this.update(cx, |app, cx| {
                    if paths.len() == 1 {
                        app.open_in_reader(&first, None, cx);
                    } else if paths
                        .iter()
                        .all(|p| DocumentFormat::from_extension(p) == Some(DocumentFormat::Pdf))
                    {
                        app.controller.open_merge_from_tools_launcher(paths);
                    } else if paths
                        .iter()
                        .all(|p| DocumentFormat::from_extension(p) == Some(DocumentFormat::Jpeg))
                    {
                        app.open_convert_for_path(&first);
                        app.convert_inputs = paths;
                    } else {
                        app.status_message =
                            Some("Choose one document, multiple PDFs or multiple JPGs.".into());
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }
    fn file_item(
        &self,
        doc: &DocumentRecord,
        layout: Layout,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let path = doc.path.clone();
        let menu_path = path.clone();
        let toggle_path = path.clone();
        let active = self.controller.library.active_row.as_ref() == Some(&path);
        let checked = self.controller.library.checked_files.contains(&path);
        let (status, color) = check_badge(&doc.check_status, self.controller.settings.language, p);
        let grid = self.tab.view == LibraryViewMode::Grid;
        let checkbox = div()
            .id("check")
            .flex_none()
            .size(px(16.))
            .rounded(px(5.))
            .border_1()
            .border_color(if checked { p.accent } else { p.text_muted })
            .bg(if checked { p.accent } else { p.surface })
            .cursor_pointer()
            .when(checked, |d| d.child(icon(Icon::Check, 14., p.accent_text)))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.controller.toggle_check(&toggle_path);
                cx.notify();
            }));
        let badge = div()
            .flex()
            .items_center()
            .gap_2()
            .min_w_0()
            .text_xs()
            .text_color(color)
            .child(
                div()
                    .size(px(7.))
                    .rounded_full()
                    .flex_none()
                    .border_1()
                    .border_color(color)
                    .when(!matches!(doc.check_status, CheckStatus::NotChecked), |d| {
                        d.bg(color)
                    }),
            )
            .child(div().truncate().child(status));
        let name = div()
            .truncate()
            .min_w_0()
            .font_weight(FontWeight::MEDIUM)
            .child(doc.name.clone());
        let row = div()
            .id(("document", doc.id as usize))
            .flex()
            .items_center()
            .min_w_0()
            .rounded(px(10.))
            .when(active || checked, |d| d.bg(p.selection))
            .when(!active && !checked, |d| {
                d.hover(move |s| s.bg(p.surface_hover))
            })
            .on_click(cx.listener(move |app, e: &gpui::ClickEvent, w, cx| {
                app.search_focused = false;
                app.focus_handle.focus(w, cx);
                app.controller.library.active_row = Some(path.clone());
                if e.click_count() >= 2 {
                    app.open_in_reader(&path, None, cx);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    app.controller.library.active_row = Some(menu_path.clone());
                    app.open_context_menu(
                        e.position,
                        ContextMenuTarget::Document(menu_path.clone()),
                        cx,
                    );
                }),
            );
        if grid {
            row.flex_col()
                .justify_center()
                .gap_2()
                .relative()
                .h(px(164.))
                .w(gpui::relative(1. / self.columns as f32))
                .px_2()
                .child(div().absolute().top_2().left_2().child(checkbox))
                .child(sheet(doc.format))
                .child(name.max_w_full())
                .child(badge.max_w_full())
        } else {
            let height = match self.controller.settings.appearance.list_density {
                ListDensity::Compact => 36.,
                ListDensity::Standard => 44.,
                ListDensity::Comfortable => 52.,
            };
            row.h(px(height))
                .w_full()
                .px_3()
                .gap_3()
                .child(checkbox)
                .child(file_glyph(doc.format, p))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(name)
                        .children(
                            SIX_TAGS
                                .into_iter()
                                .filter(|(tag, _)| doc.tags.iter().any(|t| t == tag))
                                .map(|(_, c)| {
                                    div().size(px(8.)).rounded_full().flex_none().bg(rgb(c))
                                }),
                        ),
                )
                .when(layout.content >= 660., |d| {
                    d.child(
                        div()
                            .w(px(124.))
                            .truncate()
                            .text_color(p.text_muted)
                            .child(doc.format.display_name()),
                    )
                })
                .when(layout.content >= 500., |d| {
                    d.child(
                        div()
                            .w(px(80.))
                            .pr_3()
                            .text_right()
                            .text_color(p.text_muted)
                            .child(file_size(doc.size_bytes)),
                    )
                })
                .child(badge.w(px(if layout.content >= 560. { 148. } else { 105. })))
        }
    }

    fn file_area(&self, layout: Layout, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.visible.rows.is_empty() {
            let empty = self.controller.documents.is_empty();
            return div()
                .id("empty")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .min_h_full()
                        .py_4()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(folder_art())
                        .child(
                            div()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(if empty {
                                    "Your document library"
                                } else {
                                    "No matching files"
                                }),
                        )
                        .child(div().text_color(p.text_muted).text_center().px_3().child(
                            if empty {
                                "Choose a folder to browse its documents here."
                            } else {
                                "Try a different search or location."
                            },
                        ))
                        .child(if empty {
                            button(
                                "empty-add",
                                Icon::PlusFolder,
                                self.controller.label(TextKey::AddLocation),
                                p,
                                true,
                            )
                            .mt_2()
                            .px_4()
                            .py_2()
                            .on_click(cx.listener(|app, _, _, cx| app.prompt_add_location(cx)))
                        } else {
                            button(
                                "show-all",
                                Icon::Library,
                                self.controller.label(TextKey::AllFiles),
                                p,
                                true,
                            )
                            .on_click(cx.listener(|app, _, _, cx| {
                                app.select_scope(Scope::All);
                                cx.notify();
                            }))
                        }),
                )
                .into_any_element();
        }
        let columns = self.columns;
        let rows = self.visible.rows.len().div_ceil(columns);
        let mut pane = div()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .px_2();
        if self.tab.view == LibraryViewMode::List {
            let sort = |id: &'static str, label: &'static str, column: SortColumn| {
                let current = self.tab.filter.sort == column;
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .hover(move |s| s.text_color(p.accent))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.tab.filter.ascending = !current || !app.tab.filter.ascending;
                        app.tab.filter.sort = column;
                        cx.notify();
                    }))
                    .child(label)
                    .when(current, |d| {
                        d.child(if self.tab.filter.ascending {
                            "↑"
                        } else {
                            "↓"
                        })
                    })
            };
            pane = pane.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(36.))
                    .gap_3()
                    .px_3()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(div().w(px(46.)))
                    .child(sort("name", "Name", SortColumn::Name).flex_1())
                    .when(layout.content >= 660., |d| {
                        d.child(div().w(px(124.)).child("Kind"))
                    })
                    .when(layout.content >= 500., |d| {
                        d.child(
                            sort("size", "Size", SortColumn::Size)
                                .w(px(80.))
                                .pr_3()
                                .justify_end(),
                        )
                    })
                    .child(
                        div()
                            .w(px(if layout.content >= 560. { 148. } else { 105. }))
                            .child(self.controller.label(TextKey::SettingsDocumentChecks)),
                    ),
            );
        }
        pane.child(
            uniform_list(
                "library-list",
                rows,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|r| {
                            let start = r * columns;
                            let end = (start + columns).min(app.visible.rows.len());
                            div()
                                .flex()
                                .w_full()
                                .children(app.visible.rows[start..end].iter().map(|&i| {
                                    app.file_item(&app.controller.documents[i], layout, p, cx)
                                        .into_any_element()
                                }))
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.tab.scroll)
            .flex_1()
            .min_h_0(),
        )
        .into_any_element()
    }

    fn inspector(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.controller.settings.language;
        let mut panel = div()
            .id("inspector")
            .w(px(280.))
            .flex_none()
            .h_full()
            .overflow_y_scroll()
            .bg(p.bg)
            .px_4()
            .py_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_4()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t(lang, TextKey::Details)),
                    )
                    .child(
                        button("close-inspector", Icon::Close, "", p, false).on_click(cx.listener(
                            |app, _, _, cx| {
                                app.controller.details_drawer_open = false;
                                cx.notify();
                            },
                        )),
                    ),
            );
        let count = self.controller.library.checked_files.len();
        if count > 1 {
            return panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .items_center()
                    .child(folder_art())
                    .child(format!("{count} selected"))
                    .child(
                        button(
                            "merge-selected",
                            Icon::Organize,
                            t(lang, TextKey::MergePdfs),
                            p,
                            true,
                        )
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.open_selected_merge();
                            cx.notify();
                        })),
                    ),
            );
        }
        let selected = self.controller.library.checked_files.first().or(self
            .controller
            .library
            .active_row
            .as_ref());
        let Some(doc) =
            selected.and_then(|path| self.controller.documents.iter().find(|d| d.path == *path))
        else {
            return panel.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(count_plate(self.visible.rows.len()))
                    .child(
                        div()
                            .text_base()
                            .max_w_full()
                            .truncate()
                            .child(self.tab.filter.scope.title(lang)),
                    )
                    .child(div().text_color(p.text_muted).child("Select a document")),
            );
        };
        let (status, color) = check_badge(&doc.check_status, lang, p);
        let path = doc.path.clone();
        let convert = path.clone();
        let pdf = doc.format == DocumentFormat::Pdf;
        panel =
            panel
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .pb_3()
                        .child(format_plate(doc.format))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .mt_2()
                                .text_base()
                                .text_center()
                                .max_w_full()
                                .truncate()
                                .child(doc.name.clone()),
                        )
                        .child(div().text_color(p.text_muted).child(format!(
                            "{} · {}",
                            doc.format.display_name(),
                            file_size(doc.size_bytes)
                        )))
                        .child(div().text_color(color).text_sm().child(status))
                        .child(
                            button("open-doc", Icon::File, t(lang, TextKey::Open), p, true)
                                .w_full()
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.open_in_reader(&path, None, cx)
                                })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(p.text_muted)
                        .truncate()
                        .child(doc.path.display().to_string()),
                )
                .child(heading(t(lang, TextKey::Tags), p))
                .child(div().flex().gap_2().flex_wrap().children(
                    SIX_TAGS.into_iter().enumerate().map(|(i, (tag, hex))| {
                        let set = doc.tags.iter().any(|s| s == tag);
                        let path = doc.path.clone();
                        div()
                            .id(("assign", i))
                            .px_2()
                            .py_1()
                            .rounded(px(8.))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .bg(if set { p.accent } else { p.surface })
                            .text_color(if set { p.accent_text } else { p.text })
                            .hover(|s| s.opacity(0.8))
                            .child(div().size(px(8.)).rounded_full().bg(rgb(hex)))
                            .child(tag)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if set {
                                    let _ = app.catalog.remove_tag(&path, tag);
                                } else {
                                    let _ = app.catalog.assign_tag(&path, tag);
                                }
                                app.reload_catalog_state();
                                cx.notify();
                            }))
                    }),
                ))
                .child(heading(t(lang, TextKey::Tools), p))
                .child(
                    button(
                        "convert-doc",
                        Icon::Convert,
                        t(
                            lang,
                            if pdf {
                                TextKey::ConvertFromPdf
                            } else {
                                TextKey::ConvertToPdf
                            },
                        ),
                        p,
                        false,
                    )
                    .justify_start()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.open_convert_for_path(&convert);
                        cx.notify();
                    })),
                );
        if pdf {
            let split = doc.path.clone();
            panel = panel.child(
                button(
                    "split-doc",
                    Icon::Organize,
                    t(lang, TextKey::SplitPdf),
                    p,
                    false,
                )
                .justify_start()
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.open_organize_single(OrganizeMode::Split, &split, cx);
                    cx.notify();
                })),
            );
            for (id, glyph, key, mode) in [
                (
                    "compress",
                    Icon::Compress,
                    TextKey::CompressPdf,
                    OptimizeMode::Compress,
                ),
                ("ocr", Icon::Scan, TextKey::OcrPdf, OptimizeMode::Ocr),
            ] {
                let path = doc.path.clone();
                panel = panel.child(
                    button(id, glyph, t(lang, key), p, false)
                        .justify_start()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.set_optimize_source(Some(path.clone()));
                            app.controller.screen = AppScreen::OptimizeWorkspace(mode);
                            cx.notify();
                        })),
                );
            }
        }
        panel
    }

    pub(super) fn document_dialog(&self, p: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (path, sha, action @ (ActionKind::OpenReader | ActionKind::Preview)) =
            self.pending_confirmation.clone()?
        else {
            return None;
        };
        let lang = self.controller.settings.language;
        let card = div()
            .bg(p.surface)
            .p_5()
            .shadow_lg()
            .rounded(px(20.))
            .w(px(405.))
            .max_w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child(icon(Icon::Alert, 32., p.warning))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(lang, TextKey::CheckIncomplete)),
            )
            .child(div().truncate().child(file_label(&path)))
            .child("This document could not be fully checked. Open it once anyway?")
            .child(
                div()
                    .mt_2()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(
                        button(
                            "cancel-open",
                            Icon::Close,
                            t(lang, TextKey::Cancel),
                            p,
                            false,
                        )
                        .on_click(cx.listener(|app, _, _, cx| {
                            app.dismiss_dialog();
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "confirm-open",
                            Icon::File,
                            t(lang, TextKey::OpenAnyway),
                            p,
                            true,
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.dismiss_dialog();
                            let confirmation = Some(OneTimeConfirmation {
                                file_sha256: sha.clone(),
                                action: action.clone(),
                            });
                            if action == ActionKind::Preview {
                                app.load_page_count(&path, confirmation, cx);
                            } else {
                                app.open_in_reader(&path, confirmation, cx);
                            }
                        })),
                    ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x17161166))
                .p_3()
                .flex()
                .items_center()
                .justify_center()
                .child(card.with_animation(
                    "dialog",
                    Animation::new(Duration::from_millis(145)),
                    |d, v| d.opacity(v),
                ))
                .into_any_element(),
        )
    }

    pub(super) fn dismiss_dialog(&mut self) {
        self.pending_confirmation = None;
        self.status_message = None;
    }

    pub(super) fn render_library(
        &mut self,
        width: f32,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.visible
            .refresh(&self.controller.documents, &self.tab.filter);
        let layout = Layout::new(
            width,
            self.sidebar_collapsed,
            self.controller.details_drawer_open,
        );
        self.columns = layout.columns(self.tab.view);
        if !layout.narrow {
            self.sidebar_drawer = false;
        }
        let checked = self.controller.library.checked_files.len();
        let mut center = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .when(!layout.narrow, |d| d.rounded(px(20.)).overflow_hidden())
            .child(self.toolbar(layout, p, cx))
            .child(self.actions(p, cx))
            .children(self.render_workspace_busy_banner(p, cx))
            .child(self.file_area(layout, p, cx));
        let status = div()
            .flex_none()
            .border_t_1()
            .border_color(p.border)
            .px_3()
            .py_1()
            .flex()
            .gap_2()
            .items_center()
            .text_xs()
            .text_color(p.text_muted)
            .child(
                button(
                    "sort",
                    Icon::Sort,
                    format!(
                        "{:?} {}",
                        self.tab.filter.sort,
                        if self.tab.filter.ascending {
                            "↑"
                        } else {
                            "↓"
                        }
                    ),
                    p,
                    false,
                )
                .text_xs()
                .on_click(cx.listener(|app, _, _, cx| {
                    let f = &mut app.tab.filter;
                    if !f.ascending {
                        f.sort = match f.sort {
                            SortColumn::Name => SortColumn::Size,
                            SortColumn::Size => SortColumn::Modified,
                            SortColumn::Modified => SortColumn::Name,
                        };
                    }
                    f.ascending = !f.ascending;
                    cx.notify();
                })),
            )
            .child(div().flex_1().min_w_0().truncate().child(format!(
                "{} {}",
                self.visible.rows.len(),
                if self.visible.rows.len() == 1 {
                    "file"
                } else {
                    "files"
                }
            )))
            .when(
                checked > 0 || self.controller.library.active_row.is_some(),
                |d| {
                    d.child(
                        button("batch", Icon::Shield, "Check files", p, false)
                            .text_xs()
                            .on_click(cx.listener(|app, _, _, cx| {
                                let mut paths = app.controller.library.checked_files.clone();
                                if paths.is_empty() {
                                    paths.extend(app.controller.library.active_row.clone());
                                }
                                app.batch_check_targets(paths, cx);
                            })),
                    )
                },
            )
            .when(checked > 0, |d| {
                d.child(
                    button(
                        "clear-checks",
                        Icon::Close,
                        format!("{checked} selected"),
                        p,
                        false,
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.controller.library.checked_files.clear();
                        cx.notify();
                    })),
                )
            });
        center = center.child(status);
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .overflow_hidden()
            .text_color(p.text)
            .bg(p.bg)
            .when(layout.sidebar, |d| d.child(self.sidebar(p, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .when(!layout.narrow, |d| {
                        d.py_2()
                            .when(!layout.sidebar, |d| d.pl_2())
                            .when(!layout.inspector, |d| d.pr_2())
                    })
                    .child(center),
            )
            .when(layout.inspector, |d| d.child(self.inspector(p, cx)));
        if let Some(msg) = self.status_message.clone()
            && !self.is_busy
            && self.pending_confirmation.is_none()
        {
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(48.))
                    .left_3()
                    .right_3()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .max_w_full()
                            .rounded_lg()
                            .shadow_lg()
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .p_2()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(icon(Icon::Shield, 18., p.accent))
                            .child(div().min_w_0().truncate().child(msg))
                            .child(button("dismiss", Icon::Close, "", p, false).on_click(
                                cx.listener(|app, _, _, cx| {
                                    app.status_message = None;
                                    cx.notify();
                                }),
                            ))
                            .with_animation(
                                "notification",
                                Animation::new(Duration::from_millis(160)),
                                |d, v| d.opacity(v),
                            ),
                    ),
            );
        }
        if self.sidebar_drawer || (!layout.inspector && self.controller.details_drawer_open) {
            let side = self.sidebar_drawer;
            let panel = if side {
                self.sidebar(p, cx).into_any_element()
            } else {
                self.inspector(p, cx).into_any_element()
            };
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x17161155))
                    .flex()
                    .when(!side, |d| d.justify_end())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|app, _, _, cx| {
                            app.sidebar_drawer = false;
                            app.controller.details_drawer_open = false;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .h_full()
                            .shadow_lg()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(panel)
                            .with_animation(
                                "drawer",
                                Animation::new(Duration::from_millis(150)),
                                |d, v| d.opacity(v),
                            ),
                    ),
            );
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_panels_do_not_take_space_from_files() {
        for width in [480., 660., 800., 1024., 1199., 1200., 1366.] {
            let layout = Layout::new(width, false, true);
            assert!(layout.content >= 480.);
            assert_eq!(layout.inspector, width >= 1200.);
            assert_eq!(layout.sidebar, width >= 830.);
            assert_eq!(layout.columns(LibraryViewMode::List), 1);
            assert!(layout.columns(LibraryViewMode::Grid) > 0);
            let collapsed = Layout::new(width, true, true);
            assert!(!collapsed.sidebar);
            assert!(collapsed.content >= layout.content);
        }
    }

    #[test]
    fn search_and_sort_use_catalog_indices_after_scope_changes() {
        let records: Vec<_> = ["old/Zebra.pdf", "new/ABC.pdf", "new/Budget.pdf"]
            .iter()
            .enumerate()
            .map(|(idx, path)| DocumentRecord {
                id: idx as i64,
                path: path.into(),
                name: file_label(Path::new(path)),
                format: DocumentFormat::Pdf,
                size_bytes: idx as u64,
                modified_epoch_secs: 0,
                check_status: CheckStatus::NotChecked,
                last_checked_sha256: None,
                tags: vec![],
            })
            .collect();
        let mut filter = LibraryTab::new(LibraryViewMode::List).filter;
        let mut visible = VisibleFiles::default();
        visible.refresh(&records, &filter);
        assert_eq!(visible.rows, [1, 2, 0]);
        filter.scope = Scope::Folder("new".into());
        filter.ascending = false;
        visible.refresh(&records, &filter);
        assert_eq!(visible.rows, [2, 1]);
        filter.search = "abc".into();
        visible.refresh(&records, &filter);
        assert_eq!(visible.rows, [1]);
    }
}
