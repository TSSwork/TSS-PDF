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
    pub ink: Rgba,
    pub lime: Rgba,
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
                bg: rgb(0x1a1a19),
                selection: rgb(0x484139),
                sidebar_bg: rgb(0x1a1a19),
                surface: rgb(0x242423),
                surface_hover: rgb(0x323230),
                border: rgb(0x41413e),
                text: rgb(0xf7f6ee),
                text_muted: rgb(0xafafa8),
                ink: rgb(0xff8b59),
                lime: rgb(0xd7fa51),
                accent: rgb(0xf5f4ee),
                accent_text: rgb(0x20201e),
                success: rgb(0x70d5a3),
                warning: rgb(0xf4b765),
                danger: rgb(0xff8271),
            },
            ThemeMode::Light | ThemeMode::System => Self {
                bg: rgb(0xeeece7),
                selection: rgb(0xfce8d9),
                sidebar_bg: rgb(0xeeece7),
                surface: rgb(0xfdfcf9),
                surface_hover: rgb(0xe8e6df),
                border: rgb(0xdfddd5),
                text: rgb(0x222320),
                text_muted: rgb(0x66665f),
                ink: rgb(0xc4460f),
                lime: rgb(0xd7fa51),
                accent: rgb(0x252622),
                accent_text: rgb(0xfffef9),
                success: rgb(0x236c48),
                warning: rgb(0x915009),
                danger: rgb(0xb33825),
            },
        }
    }
}
