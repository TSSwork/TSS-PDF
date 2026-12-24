mod theme;
mod view;

use gpui::{AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use view::TssDesktopApp;

fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1366.0), px(768.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("TSS PDF v1.0".into()),
                    ..Default::default()
                }),
                app_id: Some("org.tsswork.tss-pdf".to_string()),
                ..Default::default()
            },
            |_window, cx| cx.new(TssDesktopApp::new),
        )
        .expect("failed to open TSS PDF window");
        cx.activate(true);
    });
}
