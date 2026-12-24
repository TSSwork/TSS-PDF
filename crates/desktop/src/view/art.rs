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
    Word,
    Table,
    Deck,
    Photo,
    Code,
    Tabs,
    PlusFolder,
}

pub(super) fn icon(kind: Icon, size: f32, color: Rgba) -> Svg {
    // One stroke scale across platforms, including systems without emoji fonts.
    let path = match kind {
        Icon::Folder => {
            "M3 9V5q0-1.5 1.5-1.5h5L12 6h7q2 0 2 2v1M4 9h16q2 0 1.8 2l-.9 7Q20.6 20 19 20H5q-1.6 0-1.9-2l-.9-7Q2 9 4 9Z"
        }
        Icon::PlusFolder => {
            "M5 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-1 M12 11v10m-5-5h10"
        }
        Icon::Library => {
            "M4 6h16a1 1 0 0 1 1 1v12a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1ZM6 3h12M9 10h6"
        }
        Icon::Search => "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0 M15 15l6 6",
        Icon::Settings => {
            "M3 7h4m5 0h9M3 17h10m5 0h3 M12 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0 M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0"
        }
        Icon::Sidebar => "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2 M9 4v16",
        Icon::Inspector => "M4 4h16q2 0 2 2v12q0 2-2 2H4q-2 0-2-2V6q0-2 2-2 M15 4v16",
        Icon::List => "M4 5h1m4 0h12M4 12h1m4 0h12M4 19h1m4 0h12",
        Icon::Grid => {
            "M3 5q0-2 2-2h3q2 0 2 2v3q0 2-2 2H5Q3 10 3 8ZM14 5q0-2 2-2h3q2 0 2 2v3q0 2-2 2h-3q-2 0-2-2ZM3 16q0-2 2-2h3q2 0 2 2v3q0 2-2 2H5q-2 0-2-2ZM14 16q0-2 2-2h3q2 0 2 2v3q0 2-2 2h-3q-2 0-2-2Z"
        }
        Icon::Add => "M4 12h16M12 4v16",
        Icon::Check => "m5 12 5 5L20 6",
        Icon::Close => "M6 6l12 12M6 18 18 6",
        Icon::Organize => "M4 3h11v14H4zM9 21h10q1 0 1-1V8M7.5 7.5h4m-4 4h2",
        Icon::Convert => "M3 8h17l-4.5-4.5M21 16H4l4.5 4.5",
        Icon::Scan => {
            "M3 8V5q0-2 2-2h3m8 0h3q2 0 2 2v3M3 16v3q0 2 2 2h3m8 0h3q2 0 2-2v-3M2 12h20M8 8h8M8 16h5"
        }
        Icon::Phone => "M7 2h10q2 0 2 2v16q0 2-2 2H7q-2 0-2-2V4q0-2 2-2M11 18h2",
        Icon::Shield => "m12 2 8 3v6q0 7-8 11-8-4-8-11V5z m-4 9 3 3 5-5",
        Icon::Sort => "M3 5h11M3 11h8M3 17h5M18 5v15l-4-4m4 4 4-4",
        Icon::Word => {
            "M3 4.5q0-1.5 1.5-1.5h15Q21 3 21 4.5v15q0 1.5-1.5 1.5h-15Q3 21 3 19.5ZM6 8l3 8 3-6 3 6 3-8"
        }
        Icon::Table => "M3 6q0-2 2-2h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2ZM3 10h18M3 15h18M10 10v10",
        Icon::Deck => "M3 4h18v13H3ZM12 17v4M9 21h6M7 13v-2m4 2V8m4 5v-3",
        Icon::Photo => {
            "M3 6q0-2 2-2h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2ZM3 17l6-6 5 5 3-3 4 4M17 8a1.3 1.3 0 1 1-2.6 0 1.3 1.3 0 1 1 2.6 0Z"
        }
        Icon::Code => "M7 7l-5 5 5 5M17 7l5 5-5 5M14 4l-4 16",
        Icon::Tabs => "M4 3h11q1 0 1 1v12H3V4q0-1 1-1ZM8 21h12q1 0 1-1V8M7 9.5h5M9.5 7v5",
        Icon::More => "M4 12h.5M12 12h.5M20 12h.5",
        Icon::File => {
            "M14 2.5H6q-1.5 0-1.5 1.5v16q0 1.5 1.5 1.5h12q1.5 0 1.5-1.5V8L14 2.5Z M14 3v5h5M8.5 12h7m-7 3.5h5"
        }
        Icon::Spinner => "M12 3a9 9 0 1 1-9 9",
        Icon::Alert => "M3 20h18L12 3zM12 10v4m0 3v.1",
        Icon::Left => "m15 5-7 7 7 7",
        Icon::Right => "m9 5 7 7-7 7",
        Icon::Pin => "m10 4 10 10m-8-8-6 4-2 0 10 10v-2l4-6M9 15l-6 6",
        Icon::Compress => "M3 10h7V3m0 7L3 3m18 11h-7v7m0-7 7 7",
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="24" height="24"><path d="{path}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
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

// Use a distinct silhouette for each format, even in monochrome.
pub(super) fn file_glyph(format: DocumentFormat, p: Palette) -> Svg {
    use DocumentFormat::*;
    let glyph = match format {
        Pdf => Icon::File,
        WordDoc | WordDocx => Icon::Word,
        ExcelXls | ExcelXlsx => Icon::Table,
        PowerPointPpt | PowerPointPptx => Icon::Deck,
        Jpeg => Icon::Photo,
        Html => Icon::Code,
    };
    icon(glyph, 18., if format == Pdf { p.ink } else { p.text_muted })
}

fn extension(format: DocumentFormat) -> &'static str {
    use DocumentFormat::*;
    match format {
        Pdf => "PDF",
        WordDoc | WordDocx => "DOC",
        ExcelXls | ExcelXlsx => "XLS",
        PowerPointPpt | PowerPointPptx => "PPT",
        Jpeg => "JPG",
        Html => "HTML",
    }
}

// Each texture is embedded once. A shared handle lets GPUI cache decoded pixels across tiles.
fn print_field(format: DocumentFormat) -> gpui::Img {
    use gpui::{Image, ImageFormat, ObjectFit, StyledImage, img};
    use std::sync::{Arc, OnceLock};
    macro_rules! plate {
        ($name:literal) => {{
            static PLATE: OnceLock<Arc<Image>> = OnceLock::new();
            PLATE
                .get_or_init(|| {
                    Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        include_bytes!(concat!("../../assets/", $name, ".png")).to_vec(),
                    ))
                })
                .clone()
        }};
    }
    use DocumentFormat::*;
    let source = match format {
        Pdf => plate!("pdf"),
        WordDoc | WordDocx => plate!("doc"),
        ExcelXls | ExcelXlsx => plate!("xls"),
        PowerPointPpt | PowerPointPptx => plate!("ppt"),
        Jpeg => plate!("jpg"),
        Html => plate!("html"),
    };
    img(source)
        .size_full()
        .absolute()
        .inset_0()
        .object_fit(ObjectFit::Fill)
}

// The display alphabet covers file labels and counts. All filenames and
// language-specific text stay in the user's UI font.
fn matrix(label: &str, pitch: f32) -> Svg {
    use std::fmt::Write;
    let width = label.len() * 6 - 1;
    let mut drawing = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} 7" width="{width}" height="7">"#
    );
    for (column, letter) in label.chars().enumerate() {
        let rows = match letter {
            'P' => [30, 17, 17, 30, 16, 16, 16],
            'D' => [30, 17, 17, 17, 17, 17, 30],
            'F' => [31, 16, 16, 30, 16, 16, 16],
            'O' => [14, 17, 17, 17, 17, 17, 14],
            'C' => [14, 17, 16, 16, 16, 17, 14],
            'X' => [17, 17, 10, 4, 10, 17, 17],
            'L' => [16, 16, 16, 16, 16, 16, 31],
            'S' => [15, 16, 16, 14, 1, 1, 30],
            'T' => [31, 4, 4, 4, 4, 4, 4],
            'J' => [7, 2, 2, 2, 2, 18, 12],
            'G' => [14, 17, 16, 23, 17, 17, 14],
            'H' => [17, 17, 17, 31, 17, 17, 17],
            'M' => [17, 27, 21, 21, 17, 17, 17],
            '0' => [14, 17, 19, 21, 25, 17, 14],
            '1' => [4, 12, 4, 4, 4, 4, 14],
            '2' => [14, 17, 1, 2, 4, 8, 31],
            '3' => [30, 1, 1, 14, 1, 1, 30],
            '4' => [2, 6, 10, 18, 31, 2, 2],
            '5' => [31, 16, 16, 30, 1, 1, 30],
            '6' => [14, 16, 16, 30, 17, 17, 14],
            '7' => [31, 1, 2, 4, 8, 8, 8],
            '8' => [14, 17, 17, 14, 17, 17, 14],
            '9' => [14, 17, 17, 15, 1, 1, 14],
            _ => unreachable!(),
        };
        for (y, bits) in rows.into_iter().enumerate() {
            for dx in 0..5 {
                if bits & (16 >> dx) != 0 {
                    let x = column * 6 + dx;
                    write!(drawing, r#"<circle cx="{x}.5" cy="{y}.5" r=".38"/>"#).unwrap();
                }
            }
        }
    }
    drawing.push_str("</svg>");
    svg()
        .data(drawing.as_bytes())
        .w(px(width as f32 * pitch))
        .h(px(7. * pitch))
        .text_color(rgb(0x211d17))
}

pub(super) fn format_plate(format: DocumentFormat) -> impl IntoElement {
    plate(format, extension(format))
}

pub(super) fn count_plate(count: usize) -> impl IntoElement {
    plate(DocumentFormat::Pdf, &count.to_string())
}

fn plate(format: DocumentFormat, label: &str) -> impl IntoElement + use<> {
    let marks = include_bytes!("../../assets/register.svg");
    div()
        .relative()
        .w_full()
        .h(px(144.))
        .rounded(px(20.))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(0xece9de))
        .child(print_field(format).rounded(px(20.)))
        .child(
            svg()
                .data(marks)
                .absolute()
                .inset_0()
                .size_full()
                .text_color(rgb(0x332919)),
        )
        .child(matrix(label, (31. / label.len() as f32).min(6.)))
}

pub(super) fn sheet(format: DocumentFormat) -> impl IntoElement {
    div()
        .w(px(64.))
        .h(px(80.))
        .flex_none()
        .rounded(px(10.))
        .shadow_sm()
        .border_1()
        .border_color(rgb(0xd4d3cd))
        .bg(rgb(0xfffefa))
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .justify_center()
                .gap_1()
                .px_2()
                .children([32., 44., 21.].map(|w| div().w(px(w)).h(px(2.)).bg(rgb(0xcac9c3)))),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .child(print_field(format).rounded_b(px(9.)))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(0x141311))
                        .child(extension(format)),
                ),
        )
}

pub(super) fn folder_art() -> impl IntoElement {
    div()
        .relative()
        .w(px(136.))
        .h(px(112.))
        .flex_none()
        .child(
            div()
                .absolute()
                .top(px(10.))
                .w(px(64.))
                .h(px(32.))
                .rounded(px(12.))
                .bg(rgb(0x393735)),
        )
        .child(
            div()
                .absolute()
                .top(px(20.))
                .w_full()
                .h(px(86.))
                .rounded(px(14.))
                .bg(rgb(0x393735)),
        )
        .child(
            div()
                .absolute()
                .left(px(14.))
                .top_0()
                .w(px(106.))
                .h(px(80.))
                .bg(rgb(0xe4e3d9))
                .rounded(px(8.))
                .shadow_sm(),
        )
        .child(
            div()
                .absolute()
                .left(px(9.))
                .top(px(9.))
                .w(px(114.))
                .h(px(80.))
                .bg(rgb(0xfffefa))
                .rounded(px(8.))
                .shadow_sm(),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .w_full()
                .h(px(80.))
                .rounded(px(14.))
                .shadow_md()
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(print_field(DocumentFormat::Pdf).rounded(px(14.)))
                .child(
                    svg()
                        .data(include_bytes!("../../assets/register.svg"))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .text_color(rgb(0x38220e)),
                )
                .child(matrix("PDF", 3.)),
        )
}

pub(super) fn mark(p: Palette) -> impl IntoElement {
    div()
        .relative()
        .size(px(32.))
        .flex_none()
        .child(
            svg()
                .data(include_bytes!("../../assets/stack.svg"))
                .size_full()
                .text_color(p.text),
        )
        .child(
            div()
                .absolute()
                .top(px(2.))
                .right_0()
                .size(px(8.))
                .rounded_full()
                .bg(rgb(0xff5c1a)),
        )
}
