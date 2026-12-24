mod theme;
mod view;

use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use view::TssDesktopApp;

fn main() {
    gpui_platform::application().run(|cx| {
        let mut initial = size(px(1320.), px(820.));
        if let Some(display) = cx.primary_display() {
            let available = display.visible_bounds().size;
            initial.width = initial.width.min(available.width * 0.92);
            initial.height = initial.height.min(available.height * 0.88);
        }
        let bounds = Bounds::centered(None, initial, cx);
        cx.open_window(
            WindowOptions {
                window_min_size: Some(size(px(480.), px(400.))),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("TSS PDF".into()),
                    ..Default::default()
                }),
                app_id: Some("org.tsswork.tss-pdf".to_string()),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    let app = TssDesktopApp::new(cx);
                    app.focus_handle.focus(window, cx);
                    app
                })
            },
        )
        .expect("failed to open TSS PDF window");
        cx.activate(true);
    });
}
