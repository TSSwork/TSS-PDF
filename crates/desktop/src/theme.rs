use gpui::{Rgba, rgb};
use tss_settings::ThemeMode;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Rgba,
    pub selection: Rgba,
    pub sidebar_bg: Rgba,
    pub surface: Rgba,
    pub surface_hover: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub accent_text: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
}

impl Palette {
    pub fn for_theme(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                bg: rgb(0x1c2029),
                selection: rgb(0x223d60),
                sidebar_bg: rgb(0x1c1f26),
                surface: rgb(0x232730),
                surface_hover: rgb(0x2c313d),
                border: rgb(0x323846),
                text: rgb(0xeef1f6),
                text_muted: rgb(0x9aa4b2),
                accent: rgb(0x458fe8),
                accent_text: rgb(0xffffff),
                success: rgb(0x2ea043),
                warning: rgb(0xd29922),
                danger: rgb(0xf85149),
            },
            ThemeMode::Light | ThemeMode::System => Self {
                bg: rgb(0xf7f9fc),
                selection: rgb(0xe0eeff),
                sidebar_bg: rgb(0xf0f4fa),
                surface: rgb(0xffffff),
                surface_hover: rgb(0xe5ebf4),
                border: rgb(0xdfe5ed),
                text: rgb(0x202b3c),
                text_muted: rgb(0x607087),
                accent: rgb(0x126acc),
                accent_text: rgb(0xffffff),
                success: rgb(0x1a7f37),
                warning: rgb(0x9a6700),
                danger: rgb(0xcf222e),
            },
        }
    }
}
