//! Theme presets, Kitty/iTerm2/Base16/Windows Terminal importers, and WCAG 2.2 AA contrast guard.
//!
//! Pure library shared by both the desktop UI and the Ratatui TUI.

mod color;
mod import;
mod presets;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use color::{Rgb, WCAG_AA_RATIO, WCAG_AAA_RATIO, auto_adjust_foreground};
pub use import::{
    MAX_THEME_FILE_BYTES, ThemeFormat, import_auto, import_base16_yaml, import_iterm2_colors,
    import_kitty_conf, import_windows_terminal_json,
};
pub use presets::{builtin_presets, preset_by_id};

/// Theme parsing or validation error.
#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("invalid color value: {0}")]
    InvalidColor(String),
    #[error("theme input exceeds maximum size of {max} bytes")]
    InputTooLarge { max: usize },
    #[error("failed to parse theme: {0}")]
    Parse(String),
}

/// 16-color ANSI terminal palette plus foreground, background, cursor, and selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalTheme {
    pub name: String,
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Rgb,
    pub selection_background: Rgb,
    pub ansi: [Rgb; 16],
}

/// UI chrome design tokens derived from or paired with a terminal theme.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTheme {
    pub is_dark: bool,
    pub background: Rgb,
    pub surface: Rgb,
    pub surface_elevated: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub text_muted: Rgb,
    pub accent: Rgb,
    pub danger: Rgb,
}

/// A named two-layer theme preset (UI tokens + terminal palette).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemePreset {
    pub id: String,
    pub name: String,
    pub terminal: TerminalTheme,
    pub ui: UiTheme,
}

/// WCAG 2.2 contrast audit result for a theme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContrastAudit {
    pub ratio: f64,
    pub meets_aa: bool,
    pub meets_aaa: bool,
    pub warning: Option<String>,
}

/// Audit foreground/background contrast against WCAG 2.2 AA (`4.5:1`) and AAA (`7.0:1`).
#[must_use]
pub fn audit_theme_contrast(theme: &TerminalTheme) -> ContrastAudit {
    let ratio = theme.foreground.contrast_ratio(theme.background);
    let meets_aa = ratio >= WCAG_AA_RATIO;
    let meets_aaa = ratio >= WCAG_AAA_RATIO;
    let warning = if meets_aa {
        None
    } else {
        Some(format!(
            "Contrast ratio {ratio:.2}:1 is below WCAG 2.2 AA minimum (4.5:1)."
        ))
    };
    ContrastAudit {
        ratio,
        meets_aa,
        meets_aaa,
        warning,
    }
}

/// Return a copy of `theme` with foreground adjusted to satisfy WCAG 2.2 AA (`4.5:1`).
#[must_use]
pub fn ensure_aa_contrast(theme: &TerminalTheme) -> TerminalTheme {
    let mut fixed = theme.clone();
    fixed.foreground = auto_adjust_foreground(fixed.foreground, fixed.background, WCAG_AA_RATIO);
    fixed
}
