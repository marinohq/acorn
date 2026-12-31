use std::collections::BTreeMap;

use serde::Deserialize;

use crate::{Rgb, TerminalTheme, ThemeError, preset_by_id};

/// Maximum accepted size of an imported theme file (256 KiB).
pub const MAX_THEME_FILE_BYTES: usize = 256 * 1024;

/// Format of an external terminal theme file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeFormat {
    KittyConf,
    Iterm2Colors,
    Base16Yaml,
    WindowsTerminalJson,
}

fn check_size(input: &str) -> Result<(), ThemeError> {
    if input.len() > MAX_THEME_FILE_BYTES {
        return Err(ThemeError::InputTooLarge {
            max: MAX_THEME_FILE_BYTES,
        });
    }
    Ok(())
}

fn default_base_theme(name: &str) -> TerminalTheme {
    let mut base = preset_by_id("catppuccin-mocha")
        .map(|p| p.terminal)
        .unwrap_or(TerminalTheme {
            name: name.to_owned(),
            background: Rgb::new(0x1e, 0x1e, 0x2e),
            foreground: Rgb::new(0xcd, 0xd6, 0xf4),
            cursor: Rgb::new(0xf5, 0xe0, 0xdc),
            selection_background: Rgb::new(0x58, 0x5b, 0x70),
            ansi: [Rgb::new(0xcd, 0xd6, 0xf4); 16],
        });
    base.name = name.to_owned();
    base
}

/// Import a Kitty `.conf` color scheme (`foreground`, `background`, `cursor`,
/// `selection_background`, `color0`..`color15`).
///
/// # Errors
/// Returns [`ThemeError`] if input is oversized or contains no valid color directives.
pub fn import_kitty_conf(name: &str, input: &str) -> Result<TerminalTheme, ThemeError> {
    check_size(input)?;
    let mut theme = default_base_theme(name);
    let mut found = 0usize;

    for raw_line in input.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(val) = parts.next() else { continue };
        // Ignore any trailing inline comment token (`color0 #112233 # comment`).
        let Ok(rgb) = Rgb::from_hex(val) else {
            continue;
        };
        match key {
            "foreground" => {
                theme.foreground = rgb;
                found += 1;
            }
            "background" => {
                theme.background = rgb;
                found += 1;
            }
            "cursor" => {
                theme.cursor = rgb;
                found += 1;
            }
            "selection_background" => {
                theme.selection_background = rgb;
                found += 1;
            }
            other if other.starts_with("color") => {
                if let Ok(idx) = other[5..].parse::<usize>()
                    && idx < 16
                {
                    theme.ansi[idx] = rgb;
                    found += 1;
                }
            }
            _ => {}
        }
    }

    if found == 0 {
        return Err(ThemeError::Parse("no Kitty color keys found".into()));
    }
    Ok(theme)
}

/// Import a Base16 / Base24 YAML scheme (`scheme:`, `base00:`..`base0F:`).
///
/// # Errors
/// Returns [`ThemeError`] if input is oversized or missing core Base16 keys.
pub fn import_base16_yaml(input: &str) -> Result<TerminalTheme, ThemeError> {
    check_size(input)?;
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut scheme_name = "Imported Base16".to_owned();

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v
            .split('#')
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim_matches('\'');
        if key == "scheme" && !val.is_empty() {
            scheme_name = val.to_owned();
        } else if !val.is_empty() {
            map.insert(key, val.to_owned());
        }
    }

    let get = |k: &str| -> Option<Rgb> { map.get(k).and_then(|v| Rgb::from_hex(v).ok()) };
    let bg = get("base00").ok_or_else(|| ThemeError::Parse("missing base00".into()))?;
    let fg = get("base05").ok_or_else(|| ThemeError::Parse("missing base05".into()))?;
    let mut theme = default_base_theme(&scheme_name);
    theme.background = bg;
    theme.foreground = fg;
    theme.cursor = fg;
    theme.selection_background = get("base02").unwrap_or_else(|| bg.mix(fg, 0.25));

    let slots = [
        (0, "base00"),
        (1, "base08"),
        (2, "base0b"),
        (3, "base0a"),
        (4, "base0d"),
        (5, "base0e"),
        (6, "base0c"),
        (7, "base05"),
        (8, "base03"),
        (9, "base08"),
        (10, "base0b"),
        (11, "base0a"),
        (12, "base0d"),
        (13, "base0e"),
        (14, "base0c"),
        (15, "base07"),
    ];
    for (idx, k) in slots {
        if let Some(c) = get(k) {
            theme.ansi[idx] = c;
        }
    }
    Ok(theme)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WindowsTerminalScheme {
    #[serde(default)]
    name: Option<String>,
    background: String,
    foreground: String,
    #[serde(default)]
    cursor_color: Option<String>,
    #[serde(default)]
    selection_background: Option<String>,
    #[serde(default)]
    black: Option<String>,
    #[serde(default)]
    red: Option<String>,
    #[serde(default)]
    green: Option<String>,
    #[serde(default)]
    yellow: Option<String>,
    #[serde(default)]
    blue: Option<String>,
    #[serde(default)]
    purple: Option<String>,
    #[serde(default)]
    cyan: Option<String>,
    #[serde(default)]
    white: Option<String>,
    #[serde(default)]
    bright_black: Option<String>,
    #[serde(default)]
    bright_red: Option<String>,
    #[serde(default)]
    bright_green: Option<String>,
    #[serde(default)]
    bright_yellow: Option<String>,
    #[serde(default)]
    bright_blue: Option<String>,
    #[serde(default)]
    bright_purple: Option<String>,
    #[serde(default)]
    bright_cyan: Option<String>,
    #[serde(default)]
    bright_white: Option<String>,
}

/// Import a Windows Terminal JSON color scheme.
///
/// # Errors
/// Returns [`ThemeError`] if input is oversized, invalid JSON, or has invalid hex colors.
pub fn import_windows_terminal_json(input: &str) -> Result<TerminalTheme, ThemeError> {
    check_size(input)?;
    let raw: WindowsTerminalScheme =
        serde_json::from_str(input).map_err(|e| ThemeError::Parse(e.to_string()))?;
    let name = raw
        .name
        .unwrap_or_else(|| "Imported Windows Terminal".to_owned());
    let mut theme = default_base_theme(&name);
    theme.background = Rgb::from_hex(&raw.background)?;
    theme.foreground = Rgb::from_hex(&raw.foreground)?;
    if let Some(c) = raw.cursor_color {
        theme.cursor = Rgb::from_hex(&c)?;
    } else {
        theme.cursor = theme.foreground;
    }
    if let Some(s) = raw.selection_background {
        theme.selection_background = Rgb::from_hex(&s)?;
    }

    let colors = [
        raw.black,
        raw.red,
        raw.green,
        raw.yellow,
        raw.blue,
        raw.purple,
        raw.cyan,
        raw.white,
        raw.bright_black,
        raw.bright_red,
        raw.bright_green,
        raw.bright_yellow,
        raw.bright_blue,
        raw.bright_purple,
        raw.bright_cyan,
        raw.bright_white,
    ];
    for (idx, maybe_hex) in colors.into_iter().enumerate() {
        if let Some(h) = maybe_hex {
            theme.ansi[idx] = Rgb::from_hex(&h)?;
        }
    }
    Ok(theme)
}

/// Import an iTerm2 `.itermcolors` XML plist color scheme.
///
/// # Errors
/// Returns [`ThemeError`] if input is oversized or contains no recognized color entries.
pub fn import_iterm2_colors(name: &str, input: &str) -> Result<TerminalTheme, ThemeError> {
    check_size(input)?;
    let mut theme = default_base_theme(name);
    let mut found = 0usize;

    let mut pos = 0;
    while let Some(key_start) = input[pos..].find("<key>") {
        let abs_key_start = pos + key_start + 5;
        let Some(key_end) = input[abs_key_start..].find("</key>") else {
            break;
        };
        let key_name = input[abs_key_start..abs_key_start + key_end].trim();
        let after_key = abs_key_start + key_end + 6;
        let Some(dict_start) = input[after_key..].find("<dict>") else {
            pos = after_key;
            continue;
        };
        let abs_dict_start = after_key + dict_start + 6;
        let Some(dict_end) = input[abs_dict_start..].find("</dict>") else {
            break;
        };
        let dict_body = &input[abs_dict_start..abs_dict_start + dict_end];
        pos = abs_dict_start + dict_end + 7;

        if let Some(rgb) = parse_iterm_color_dict(dict_body) {
            match key_name {
                "Foreground Color" => {
                    theme.foreground = rgb;
                    found += 1;
                }
                "Background Color" => {
                    theme.background = rgb;
                    found += 1;
                }
                "Cursor Color" => {
                    theme.cursor = rgb;
                    found += 1;
                }
                "Selection Color" => {
                    theme.selection_background = rgb;
                    found += 1;
                }
                other if other.starts_with("Ansi ") && other.ends_with(" Color") => {
                    let num_str = &other[5..other.len() - 6];
                    if let Ok(idx) = num_str.parse::<usize>()
                        && idx < 16
                    {
                        theme.ansi[idx] = rgb;
                        found += 1;
                    }
                }
                _ => {}
            }
        }
    }

    if found == 0 {
        return Err(ThemeError::Parse("no iTerm2 color entries found".into()));
    }
    Ok(theme)
}

fn parse_iterm_color_dict(body: &str) -> Option<Rgb> {
    let r = extract_plist_real(body, "Red Component")?;
    let g = extract_plist_real(body, "Green Component")?;
    let b = extract_plist_real(body, "Blue Component")?;
    Some(Rgb::from_f64(r, g, b))
}

fn extract_plist_real(body: &str, key: &str) -> Option<f64> {
    let needle = format!("<key>{key}</key>");
    let idx = body.find(&needle)?;
    let rest = &body[idx + needle.len()..];
    let real_start = rest.find("<real>")? + 6;
    let real_end = rest[real_start..].find("</real>")?;
    rest[real_start..real_start + real_end]
        .trim()
        .parse::<f64>()
        .ok()
}

/// Auto-detect format and import a theme string.
///
/// # Errors
/// Returns [`ThemeError`] if format detection or parsing fails.
pub fn import_auto(name: &str, input: &str) -> Result<(ThemeFormat, TerminalTheme), ThemeError> {
    let trimmed = input.trim();
    if trimmed.starts_with('{') {
        return Ok((
            ThemeFormat::WindowsTerminalJson,
            import_windows_terminal_json(trimmed)?,
        ));
    }
    if trimmed.contains("<plist") || trimmed.contains("<key>Foreground Color</key>") {
        return Ok((
            ThemeFormat::Iterm2Colors,
            import_iterm2_colors(name, trimmed)?,
        ));
    }
    if trimmed.contains("base00:") {
        return Ok((ThemeFormat::Base16Yaml, import_base16_yaml(trimmed)?));
    }
    Ok((ThemeFormat::KittyConf, import_kitty_conf(name, trimmed)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_kitty_conf() {
        let cfg = "\
# Kitty theme
foreground #cdd6f4
background #1e1e2e
cursor #f5e0dc
color0 #45475a
color1 #f38ba8
";
        let (fmt, theme) = import_auto("My Kitty", cfg).unwrap();
        assert_eq!(fmt, ThemeFormat::KittyConf);
        assert_eq!(theme.foreground.to_hex(), "#cdd6f4");
        assert_eq!(theme.background.to_hex(), "#1e1e2e");
        assert_eq!(theme.ansi[1].to_hex(), "#f38ba8");
    }

    #[test]
    fn imports_base16_yaml() {
        let yaml = r#"
scheme: "Custom Dark"
base00: "1a1b26"
base05: "c0caf5"
base08: "f7768e"
"#;
        let (fmt, theme) = import_auto("ignored", yaml).unwrap();
        assert_eq!(fmt, ThemeFormat::Base16Yaml);
        assert_eq!(theme.name, "Custom Dark");
        assert_eq!(theme.background.to_hex(), "#1a1b26");
        assert_eq!(theme.ansi[1].to_hex(), "#f7768e");
    }

    #[test]
    fn imports_windows_terminal_json() {
        let json = r##"{
            "name": "WT Test",
            "background": "#101010",
            "foreground": "#f0f0f0",
            "red": "#ff3333"
        }"##;
        let (fmt, theme) = import_auto("ignored", json).unwrap();
        assert_eq!(fmt, ThemeFormat::WindowsTerminalJson);
        assert_eq!(theme.name, "WT Test");
        assert_eq!(theme.ansi[1].to_hex(), "#ff3333");
    }

    #[test]
    fn imports_iterm2_plist() {
        let plist = r#"
<plist version="1.0"><dict>
  <key>Background Color</key>
  <dict>
    <key>Red Component</key><real>0.0</real>
    <key>Green Component</key><real>0.0</real>
    <key>Blue Component</key><real>0.0</real>
  </dict>
  <key>Foreground Color</key>
  <dict>
    <key>Red Component</key><real>1.0</real>
    <key>Green Component</key><real>1.0</real>
    <key>Blue Component</key><real>1.0</real>
  </dict>
</dict></plist>"#;
        let (fmt, theme) = import_auto("iTerm", plist).unwrap();
        assert_eq!(fmt, ThemeFormat::Iterm2Colors);
        assert_eq!(theme.background.to_hex(), "#000000");
        assert_eq!(theme.foreground.to_hex(), "#ffffff");
    }
}
