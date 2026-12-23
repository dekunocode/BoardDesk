use gpui::{Hsla, rgb, rgba};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    #[serde(rename = "dark")]
    Dark,
    #[serde(rename = "light")]
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    pub fn to_theme(self) -> Theme {
        match self {
            Self::Dark => Theme::dark(),
            Self::Light => Theme::light(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub is_dark: bool,
    pub bg: Hsla,
    pub bar_bg: Hsla,
    pub column_bg: Hsla,
    pub card_bg: Hsla,
    pub card_hover: Hsla,
    pub card_selected_bg: Hsla,
    pub card_elevated: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub border_hover: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_soft: Hsla,
    pub accent_text: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub success: Hsla,
    pub success_bg: Hsla,
    pub warning: Hsla,
    pub warning_bg: Hsla,
    pub danger: Hsla,
    pub danger_bg: Hsla,
    pub tag_text: Hsla,
    pub tag_bg: Hsla,
    pub selection_bg: Hsla,
    pub overlay_bg: Hsla,
    pub drop_highlight: Hsla,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg: rgb(0x111318).into(),
            bar_bg: rgb(0x171a21).into(),
            column_bg: rgb(0x191d25).into(),
            card_bg: rgb(0x212631).into(),
            card_hover: rgb(0x282e3b).into(),
            card_selected_bg: rgb(0x242e3f).into(),
            card_elevated: rgb(0x2c3342).into(),
            border: rgb(0x2b3240).into(),
            border_subtle: rgb(0x3a4354).into(),
            border_hover: rgb(0x64748b).into(),
            accent: rgb(0x38bdf8).into(),
            accent_hover: rgb(0x56ccf2).into(),
            accent_soft: rgba(0x38bdf826).into(),
            accent_text: rgb(0x08131d).into(),
            text_primary: rgb(0xf1f5f9).into(),
            text_secondary: rgb(0xcbd5e1).into(),
            text_muted: rgb(0x8896ab).into(),
            success: rgb(0x4ade80).into(),
            success_bg: rgba(0x4ade8022).into(),
            warning: rgb(0xfbbf24).into(),
            warning_bg: rgba(0xfbbf2422).into(),
            danger: rgb(0xf87171).into(),
            danger_bg: rgba(0xf8717124).into(),
            tag_text: rgb(0xa5b4fc).into(),
            tag_bg: rgba(0x818cf824).into(),
            selection_bg: rgba(0x38bdf844).into(),
            overlay_bg: rgba(0x00000066).into(),
            drop_highlight: rgba(0x38bdf822).into(),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg: rgb(0xf1f5f9).into(),
            bar_bg: rgb(0xe2e8f0).into(),
            column_bg: rgb(0xe9eef5).into(),
            card_bg: rgb(0xffffff).into(),
            card_hover: rgb(0xf8fafc).into(),
            card_selected_bg: rgb(0xf0f9ff).into(),
            card_elevated: rgb(0xf1f5f9).into(),
            border: rgb(0xcbd5e1).into(),
            border_subtle: rgb(0x94a3b8).into(),
            border_hover: rgb(0x475569).into(),
            accent: rgb(0x0284c7).into(),
            accent_hover: rgb(0x0369a1).into(),
            accent_soft: rgba(0x0284c71f).into(),
            accent_text: rgb(0xffffff).into(),
            text_primary: rgb(0x0f172a).into(),
            text_secondary: rgb(0x334155).into(),
            text_muted: rgb(0x64748b).into(),
            success: rgb(0x15803d).into(),
            success_bg: rgba(0x15803d1a).into(),
            warning: rgb(0xb45309).into(),
            warning_bg: rgba(0xb453091a).into(),
            danger: rgb(0xb91c1c).into(),
            danger_bg: rgba(0xdc262618).into(),
            tag_text: rgb(0x4338ca).into(),
            tag_bg: rgba(0x4f46e518).into(),
            selection_bg: rgba(0x0284c736).into(),
            overlay_bg: rgba(0x0f172a45).into(),
            drop_highlight: rgba(0x0284c718).into(),
        }
    }
}
