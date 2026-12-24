mod theme;
mod view;

use gpui::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use view::TssDesktopApp;

fn main() {
    gpui_platform::application().run(|cx| {
        let bounds = Bounds::centered(None, size(px(1366.0), px(768.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_window, cx| cx.new(TssDesktopApp::new),
        )
        .expect("failed to open TSS PDF window");
    });
}
