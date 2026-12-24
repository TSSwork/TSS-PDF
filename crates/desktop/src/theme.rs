use gpui::{Rgba, rgb};
use tss_settings::ThemeMode;

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Rgba,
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
                bg: rgb(0x16181d),
                sidebar_bg: rgb(0x1c1f26),
                surface: rgb(0x232730),
                surface_hover: rgb(0x2c313d),
                border: rgb(0x323846),
                text: rgb(0xeef1f6),
                text_muted: rgb(0x9aa4b2),
                accent: rgb(0x2f81f7),
                accent_text: rgb(0xffffff),
                success: rgb(0x2ea043),
                warning: rgb(0xd29922),
                danger: rgb(0xf85149),
            },
            ThemeMode::Light | ThemeMode::System => Self {
                bg: rgb(0xf6f8fa),
                sidebar_bg: rgb(0xedf0f4),
                surface: rgb(0xffffff),
                surface_hover: rgb(0xeef2f7),
                border: rgb(0xd0d7de),
                text: rgb(0x1b1f23),
                text_muted: rgb(0x57606a),
                accent: rgb(0x0969da),
                accent_text: rgb(0xffffff),
                success: rgb(0x1a7f37),
                warning: rgb(0x9a6700),
                danger: rgb(0xcf222e),
            },
        }
    }
}
