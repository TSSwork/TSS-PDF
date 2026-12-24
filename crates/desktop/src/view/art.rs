use super::*;
use gpui::{Animation, AnimationExt, Rgba, Svg, Transformation, percentage, svg};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Folder,
    Library,
    Search,
    Settings,
    Sidebar,
    Inspector,
    List,
    Grid,
    Add,
    Check,
    Close,
    Organize,
    Convert,
    Scan,
    Phone,
    Shield,
    Sort,
    More,
    File,
    Spinner,
    Alert,
    Left,
    Right,
    Pin,
    Compress,
    PlusFolder,
}

pub(super) fn icon(kind: Icon, size: f32, color: Rgba) -> Svg {
    // One stroke scale across platforms, including systems without emoji fonts.
    let path = match kind {
        Icon::Folder => {
            "M2 7V5a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7Z M2 9h20"
        }
        Icon::PlusFolder => {
            "M5 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-1 M12 11v10m-5-5h10"
        }
        Icon::Library => "M4 3h16v12H4z M4 19h16 M9 3v12",
        Icon::Search => "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0 M15 15l6 6",
        Icon::Settings => {
            "M3 7h4m5 0h9M3 17h10m5 0h3 M12 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0 M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0"
        }
        Icon::Sidebar => "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2 M9 4v16",
        Icon::Inspector => "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2 M15 4v16",
        Icon::List => "M4 5h1m4 0h12M4 12h1m4 0h12M4 19h1m4 0h12",
        Icon::Grid => "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
        Icon::Add => "M4 12h16M12 4v16",
        Icon::Check => "m5 12 5 5L20 6",
        Icon::Close => "M6 6l12 12M6 18 18 6",
        Icon::Organize => "M3 4h8v8H3zM14 12h7v8h-7zM16 4h4v4M8 20H4v-4",
        Icon::Convert => "M3 7h17l-4-4M21 17H4l4 4",
        Icon::Scan => "M3 8V4h5m8 0h5v4M3 16v4h5m8 0h5v-4M6 9h12m-12 3h12m-12 3h7",
        Icon::Phone => "M7 2h10q2 0 2 2v16q0 2-2 2H7q-2 0-2-2V4q0-2 2-2M11 18h2",
        Icon::Shield => "m12 2 8 3v6q0 7-8 11-8-4-8-11V5z m-4 9 3 3 5-5",
        Icon::Sort => "M3 5h11M3 11h8M3 17h5M18 5v15l-4-4m4 4 4-4",
        Icon::More => "M4 12h.5M12 12h.5M20 12h.5",
        Icon::File => "M5 2h9l5 5v15H5zM14 2v6h5M8 12h8M8 16h6",
        Icon::Spinner => "M12 3a9 9 0 1 1-9 9",
        Icon::Alert => "M3 20h18L12 3zM12 10v4m0 3v.1",
        Icon::Left => "m15 5-7 7 7 7",
        Icon::Right => "m9 5 7 7-7 7",
        Icon::Pin => "m10 4 10 10m-8-8-6 4-2 0 10 10v-2l4-6M9 15l-6 6",
        Icon::Compress => "M3 10h7V3m0 7L3 3m18 11h-7v7m0-7 7 7",
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{path}" fill="none" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
    );
    svg()
        .data(data.as_bytes())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

pub(super) fn spinner(p: Palette) -> impl IntoElement {
    icon(Icon::Spinner, 18., p.accent).with_animation(
        "progress",
        Animation::new(Duration::from_millis(850))
            .repeat()
            .with_max_fps(30.),
        |s, t| s.with_transformation(Transformation::rotate(percentage(t))),
    )
}

pub(super) fn file_color(format: DocumentFormat) -> Rgba {
    use DocumentFormat::*;
    rgb(match format {
        Pdf => 0xe34a48,
        WordDoc | WordDocx => 0x3477d9,
        ExcelXls | ExcelXlsx => 0x219569,
        PowerPointPpt | PowerPointPptx => 0xe46b31,
        Jpeg => 0x995bd2,
        Html => 0x158995,
    })
}

pub(super) fn sheet(format: DocumentFormat) -> impl IntoElement {
    let label = match format {
        DocumentFormat::Pdf => "PDF",
        DocumentFormat::WordDoc | DocumentFormat::WordDocx => "DOC",
        DocumentFormat::ExcelXls | DocumentFormat::ExcelXlsx => "XLS",
        DocumentFormat::PowerPointPpt | DocumentFormat::PowerPointPptx => "PPT",
        DocumentFormat::Jpeg => "JPG",
        DocumentFormat::Html => "HTML",
    };
    div()
        .relative()
        .flex_shrink_0()
        .w(px(52.))
        .h(px(66.))
        .rounded_md()
        .bg(rgb(0xffffff))
        .shadow_sm()
        .border_1()
        .border_color(rgb(0xd9dfe9))
        .children([28., 34., 22.].into_iter().enumerate().map(|(i, w)| {
            div()
                .absolute()
                .left(px(9.))
                .top(px(12. + i as f32 * 7.))
                .h(px(3.))
                .w(px(w))
                .rounded_full()
                .bg(rgb(0xd6dfec))
        }))
        .child(
            div()
                .absolute()
                .left(px(-5.))
                .bottom(px(8.))
                .bg(file_color(format))
                .rounded(px(4.))
                .px_2()
                .text_size(px(11.))
                .line_height(px(19.))
                .text_color(rgb(0xffffff))
                .font_weight(gpui::FontWeight::BOLD)
                .child(label),
        )
}

pub(super) fn folder_art() -> impl IntoElement {
    div()
        .relative()
        .w(px(108.))
        .h(px(94.))
        .flex_shrink_0()
        .child(
            div()
                .absolute()
                .top(px(7.))
                .left_0()
                .w(px(47.))
                .h(px(24.))
                .rounded_lg()
                .bg(rgb(0x2788dd)),
        )
        .child(
            div()
                .absolute()
                .top(px(16.))
                .w_full()
                .h(px(71.))
                .rounded_lg()
                .bg(rgb(0x2788dd)),
        )
        .child(
            div()
                .absolute()
                .left(px(29.))
                .top_0()
                .child(sheet(DocumentFormat::Pdf)),
        )
        .child(
            div()
                .absolute()
                .top(px(34.))
                .w_full()
                .h(px(53.))
                .rounded_lg()
                .shadow_md()
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(rgb(0x88daff), 0.),
                    gpui::linear_color_stop(rgb(0x399ff4), 1.),
                )),
        )
}
