use crate::{Rgb, TerminalTheme, ThemePreset, UiTheme};

const fn hex(v: u32) -> Rgb {
    Rgb::new(
        ((v >> 16) & 0xff) as u8,
        ((v >> 8) & 0xff) as u8,
        (v & 0xff) as u8,
    )
}

#[allow(clippy::too_many_arguments)]
fn make_preset(
    id: &str,
    name: &str,
    is_dark: bool,
    bg: u32,
    fg: u32,
    cursor: u32,
    selection: u32,
    accent: u32,
    danger: u32,
    ansi: [u32; 16],
) -> ThemePreset {
    let background = hex(bg);
    let foreground = hex(fg);
    let surface = if is_dark {
        background.mix(hex(0xffffff), 0.05)
    } else {
        background.mix(hex(0x000000), 0.04)
    };
    let surface_elevated = if is_dark {
        background.mix(hex(0xffffff), 0.10)
    } else {
        background.mix(hex(0x000000), 0.08)
    };
    let border = if is_dark {
        background.mix(foreground, 0.18)
    } else {
        background.mix(foreground, 0.20)
    };
    let text_muted = foreground.mix(background, 0.30);

    let terminal = TerminalTheme {
        name: name.to_owned(),
        background,
        foreground,
        cursor: hex(cursor),
        selection_background: hex(selection),
        ansi: ansi.map(hex),
    };
    let ui = UiTheme {
        is_dark,
        background,
        surface,
        surface_elevated,
        border,
        text: foreground,
        text_muted,
        accent: hex(accent),
        danger: hex(danger),
    };
    ThemePreset {
        id: id.to_owned(),
        name: name.to_owned(),
        terminal,
        ui,
    }
}

/// Return all built-in MIT/permissive theme presets.
#[must_use]
pub fn builtin_presets() -> Vec<ThemePreset> {
    vec![
        make_preset(
            "catppuccin-mocha",
            "Catppuccin Mocha",
            true,
            0x1e1e2e,
            0xcdd6f4,
            0xf5e0dc,
            0x585b70,
            0x89b4fa,
            0xf38ba8,
            [
                0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
                0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8,
            ],
        ),
        make_preset(
            "catppuccin-macchiato",
            "Catppuccin Macchiato",
            true,
            0x24273a,
            0xcad3f5,
            0xf4dbd6,
            0x5b6078,
            0x8aadf4,
            0xed8796,
            [
                0x494d64, 0xed8796, 0xa6da95, 0xeed49f, 0x8aadf4, 0xf5bde6, 0x8bd5ca, 0xb8c0e0,
                0x5b6078, 0xed8796, 0xa6da95, 0xeed49f, 0x8aadf4, 0xf5bde6, 0x8bd5ca, 0xa5adcb,
            ],
        ),
        make_preset(
            "catppuccin-frappe",
            "Catppuccin Frappe",
            true,
            0x303446,
            0xc6d0f5,
            0xf2d5cf,
            0x626880,
            0x8caaee,
            0xe78284,
            [
                0x51576d, 0xe78284, 0xa6d189, 0xe5c890, 0x8caaee, 0xf4b8e4, 0x81c8be, 0xb5bfe2,
                0x626880, 0xe78284, 0xa6d189, 0xe5c890, 0x8caaee, 0xf4b8e4, 0x81c8be, 0xa5adce,
            ],
        ),
        make_preset(
            "catppuccin-latte",
            "Catppuccin Latte",
            false,
            0xeff1f5,
            0x4c4f69,
            0xdc8a78,
            0xacb0be,
            0x1e66f5,
            0xd20f39,
            [
                0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
                0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xbcc0cc,
            ],
        ),
        make_preset(
            "tokyo-night",
            "Tokyo Night",
            true,
            0x1a1b26,
            0xc0caf5,
            0xc0caf5,
            0x33467c,
            0x7aa2f7,
            0xf7768e,
            [
                0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
                0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
            ],
        ),
        make_preset(
            "gruvbox-dark",
            "Gruvbox Dark",
            true,
            0x282828,
            0xebdbb2,
            0xebdbb2,
            0x504945,
            0x83a598,
            0xfb4934,
            [
                0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
                0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
            ],
        ),
        make_preset(
            "gruvbox-light",
            "Gruvbox Light",
            false,
            0xfbf1c7,
            0x3c3836,
            0x3c3836,
            0xd5c4a1,
            0x076678,
            0x9d0006,
            [
                0xfbf1c7, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0x7c6f64,
                0x928374, 0x9d0006, 0x79740e, 0xb57614, 0x076678, 0x8f3f71, 0x427b58, 0x3c3836,
            ],
        ),
        make_preset(
            "nord",
            "Nord",
            true,
            0x2e3440,
            0xd8dee9,
            0xd8dee9,
            0x4c566a,
            0x88c0d0,
            0xbf616a,
            [
                0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
                0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4,
            ],
        ),
        make_preset(
            "dracula",
            "Dracula",
            true,
            0x282a36,
            0xf8f8f2,
            0xf8f8f2,
            0x44475a,
            0xbd93f9,
            0xff5555,
            [
                0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
                0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
            ],
        ),
        make_preset(
            "rose-pine",
            "Rose Pine",
            true,
            0x191724,
            0xe0def4,
            0x524f67,
            0x403d52,
            0xc4a7e7,
            0xeb6f92,
            [
                0x26233a, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4,
                0x6e6a86, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4,
            ],
        ),
        make_preset(
            "solarized-dark",
            "Solarized Dark",
            true,
            0x002b36,
            0x93a1a1,
            0x93a1a1,
            0x073642,
            0x268bd2,
            0xdc322f,
            [
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
                0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            ],
        ),
        make_preset(
            "solarized-light",
            "Solarized Light",
            false,
            0xfdf6e3,
            0x586e75,
            0x586e75,
            0xeee8d5,
            0x268bd2,
            0xdc322f,
            [
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
                0x002b36, 0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            ],
        ),
        make_preset(
            "one-dark",
            "One Dark",
            true,
            0x282c34,
            0xabb2bf,
            0x528bff,
            0x3e4451,
            0x61afef,
            0xe06c75,
            [
                0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
                0x5c6370, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff,
            ],
        ),
        // --- Monkeytype & Community Favorites ---
        make_preset(
            "serika-dark",
            "Serika Dark",
            true,
            0x323437,
            0xd1d0c5,
            0xe2b714,
            0x4c4f54,
            0xe2b714,
            0xca4754,
            [
                0x2c2e31, 0xca4754, 0x98c379, 0xe2b714, 0x61afef, 0xc678dd, 0x56b6c2, 0xd1d0c5,
                0x646669, 0xda3333, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "serika-light",
            "Serika Light",
            false,
            0xe1e1e3,
            0x323437,
            0xe2b714,
            0xd1d0c5,
            0xb58900,
            0xca4754,
            [
                0x323437, 0xca4754, 0x40a02b, 0xb58900, 0x1e66f5, 0x8839ef, 0x179299, 0x646669,
                0x4c4f54, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0x8839ef, 0x179299, 0x2c2e31,
            ],
        ),
        make_preset(
            "carbon",
            "Carbon",
            true,
            0x313131,
            0xf5e6c8,
            0xf66e0d,
            0x4b4b4b,
            0xf66e0d,
            0xe72d2d,
            [
                0x2b2b2b, 0xe72d2d, 0x98c379, 0xf66e0d, 0x61afef, 0xc678dd, 0x56b6c2, 0xf5e6c8,
                0x616161, 0xff5555, 0xa6e3a1, 0xff9933, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "botanical",
            "Botanical",
            true,
            0x2d433e,
            0xeaf1f3,
            0x92b4a7,
            0x436059,
            0x92b4a7,
            0xe06c75,
            [
                0x22332f, 0xe06c75, 0x92b4a7, 0xe5c07b, 0x7fb4ca, 0xc678dd, 0x81c8be, 0xeaf1f3,
                0x49675f, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "8008",
            "8008",
            true,
            0x333a45,
            0xe9ecf0,
            0xf44c7f,
            0x4a5464,
            0xf44c7f,
            0xda3333,
            [
                0x2e343d, 0xf44c7f, 0x98c379, 0xe5c07b, 0x7aa2f7, 0xc678dd, 0x7dcfff, 0xe9ecf0,
                0x5a6475, 0xff6b9d, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "olivia",
            "Olivia",
            true,
            0x1c1b1d,
            0xf2efed,
            0xdeaf9d,
            0x363438,
            0xdeaf9d,
            0xcf6679,
            [
                0x262527, 0xcf6679, 0xa6e3a1, 0xdeaf9d, 0x89b4fa, 0xe2b4bd, 0x94e2d5, 0xf2efed,
                0x4e3e3e, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "laser",
            "Laser",
            true,
            0x221b44,
            0xdbe7e8,
            0x009eaf,
            0x3c2e78,
            0x009eaf,
            0xff4c78,
            [
                0x1b1536, 0xff4c78, 0x00e5a0, 0xf9e2af, 0x009eaf, 0xb82356, 0x00d9ff, 0xdbe7e8,
                0x5a4a94, 0xff6b9d, 0x50fa7b, 0xf1fa8c, 0x38bdf8, 0xff79c6, 0x8be9fd, 0xffffff,
            ],
        ),
        make_preset(
            "miami-nights",
            "Miami Nights",
            true,
            0x18181a,
            0xeeeeee,
            0xe4609b,
            0x313136,
            0x47bac0,
            0xe4609b,
            [
                0x222226, 0xe4609b, 0x47bac0, 0xf9e2af, 0x61afef, 0xe4609b, 0x47bac0, 0xeeeeee,
                0x52525b, 0xff79b0, 0x6ee7b7, 0xfef08a, 0x93c5fd, 0xf472b6, 0x67e8f9, 0xffffff,
            ],
        ),
        make_preset(
            "bento",
            "Bento",
            true,
            0x2d394d,
            0xfffaf8,
            0xff7a90,
            0x4a5b78,
            0xff7a90,
            0xee2a3a,
            [
                0x263041, 0xff7a90, 0x98c379, 0xf9e2af, 0x6791c9, 0xc678dd, 0x7dcfff, 0xfffaf8,
                0x4a5b78, 0xff94a6, 0xa6e3a1, 0xfef08a, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "cyberspace",
            "Cyberspace",
            true,
            0x181c18,
            0xc2fbe1,
            0x00ce7c,
            0x2a362a,
            0x00ce7c,
            0xff5f5f,
            [
                0x131613, 0xff5f5f, 0x00ce7c, 0xf9e2af, 0x38bdf8, 0x9578d3, 0x2dd4bf, 0xc2fbe1,
                0x3f4f3f, 0xff7b7b, 0x34d399, 0xfef08a, 0x7dd3fc, 0xc084fc, 0x5eead4, 0xffffff,
            ],
        ),
        make_preset(
            "mizu",
            "Mizu",
            true,
            0x253746,
            0xeaf5f8,
            0x85c1e9,
            0x3b5368,
            0x85c1e9,
            0xf38ba8,
            [
                0x1d2b37, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x85c1e9, 0xc4a7e7, 0x94e2d5, 0xeaf5f8,
                0x4e6b84, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0xaed6f1, 0xd8b4fe, 0x94e2d5, 0xffffff,
            ],
        ),
        make_preset(
            "kanagawa",
            "Kanagawa Wave",
            true,
            0x1f1f28,
            0xdcd7ba,
            0xc8c093,
            0x2d4f67,
            0x7e9cd8,
            0xc34043,
            [
                0x16161d, 0xc34043, 0x76946a, 0xc0a36e, 0x7e9cd8, 0x957fb8, 0x6a9589, 0xc8c093,
                0x727169, 0xe82424, 0x98bb6c, 0xe6c384, 0x7fb4ca, 0x938aa9, 0x7aa89f, 0xdcd7ba,
            ],
        ),
        make_preset(
            "everforest-dark",
            "Everforest Dark",
            true,
            0x2d353b,
            0xd3c6aa,
            0xa7c080,
            0x475258,
            0xa7c080,
            0xe67e80,
            [
                0x343f44, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa,
                0x56635f, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xfffbef,
            ],
        ),
        make_preset(
            "ayu-mirage",
            "Ayu Mirage",
            true,
            0x1f2430,
            0xcbccc6,
            0xffcc66,
            0x33415e,
            0xffcc66,
            0xf28779,
            [
                0x191e2a, 0xed8274, 0xa6cc70, 0xfad07b, 0x6dcbfa, 0xcfbafa, 0x90e1c6, 0xc7c7c7,
                0x686868, 0xf28779, 0xbae67e, 0xffd580, 0x73d0ff, 0xd4bfff, 0x95e6cb, 0xffffff,
            ],
        ),
        make_preset(
            "monokai-pro",
            "Monokai Pro",
            true,
            0x2d2a2e,
            0xfcfcfa,
            0xffd866,
            0x403e41,
            0xffd866,
            0xff6188,
            [
                0x403e41, 0xff6188, 0xa9dc76, 0xffd866, 0xfc9867, 0xab9df2, 0x78dce8, 0xfcfcfa,
                0x727072, 0xff6188, 0xa9dc76, 0xffd866, 0xfc9867, 0xab9df2, 0x78dce8, 0xfcfcfa,
            ],
        ),
    ]
}

/// Find a built-in preset by its stable `id` (e.g. `"catppuccin-mocha"`).
#[must_use]
pub fn preset_by_id(id: &str) -> Option<ThemePreset> {
    builtin_presets().into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WCAG_AA_RATIO;

    #[test]
    fn all_builtin_presets_meet_wcag_aa() {
        let presets = builtin_presets();
        assert!(presets.len() >= 12);
        for p in presets {
            let ratio = p.terminal.foreground.contrast_ratio(p.terminal.background);
            assert!(
                ratio >= WCAG_AA_RATIO,
                "preset {} failed WCAG AA: ratio={ratio:.2}",
                p.id
            );
        }
    }
}
