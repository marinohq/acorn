//! Themes and options of the terminal app, kept in `tui.json` in the settings folder.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use ratatui::style::Color;
use ratatui::widgets::BorderType;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::keys::Keymap;

const FILE: &str = "tui.json";
const LOOKS_FOLDER: &str = "looks";
const MAX_SETTINGS: u64 = 64 * 1024;
/// The same limit as in the desktop app.
const MAX_LOOK: u64 = 16 * 1024;
const MAX_LOOKS: usize = 200;
/// The looks of the desktop app.
const BUNDLED: &str = include_str!("../../../community/looks/index.json");
/// The theme that uses whatever colours the terminal has.
pub const TERMINAL: &str = "Terminal colours";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Borders {
    #[default]
    Rounded,
    Plain,
    Thick,
    Double,
}

impl Borders {
    const ALL: [Self; 4] = [Self::Rounded, Self::Plain, Self::Thick, Self::Double];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rounded => "Rounded",
            Self::Plain => "Plain",
            Self::Thick => "Thick",
            Self::Double => "Double",
        }
    }

    #[must_use]
    pub const fn kind(self) -> BorderType {
        match self {
            Self::Rounded => BorderType::Rounded,
            Self::Plain => BorderType::Plain,
            Self::Thick => BorderType::Thick,
            Self::Double => BorderType::Double,
        }
    }

    #[must_use]
    pub fn step(self, by: isize) -> Self {
        let at = Self::ALL.iter().position(|b| *b == self).unwrap_or(0);
        let len = Self::ALL.len();
        Self::ALL[(at + len).saturating_add_signed(by) % len]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The name of a look, or [`TERMINAL`].
    pub theme: String,
    pub borders: Borders,
    /// Fill the window with the theme's background. Off lets a see-through terminal shine.
    pub background: bool,
    /// The panel with everything about the selected row.
    pub details: bool,
    /// The keys at the bottom.
    pub hints: bool,
    pub keys: BTreeMap<String, Vec<String>>,
    /// What a newer version wrote stays in the file.
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: TERMINAL.to_owned(),
            borders: Borders::default(),
            background: true,
            details: true,
            hints: true,
            keys: BTreeMap::new(),
            other: Map::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

#[derive(Deserialize)]
struct TerminalColors {
    foreground: Rgb,
    background: Rgb,
    selection_background: Rgb,
    ansi: [Rgb; 16],
}

#[derive(Deserialize)]
struct UiColors {
    border: Rgb,
    text_muted: Rgb,
    accent: Rgb,
}

/// The parts of a look (`acorn-look/1`) that a terminal can show.
#[derive(Deserialize)]
struct LookFile {
    format: String,
    name: String,
    mode: String,
    terminal: Option<TerminalColors>,
    ui: Option<UiColors>,
}

#[derive(Deserialize)]
struct LookList {
    looks: Vec<LookFile>,
}

/// Lines of a terminal are thin. The border colour of the desktop app alone is too faint for them.
fn line_of(ui: &UiColors) -> Rgb {
    let (a, b) = (ui.border, ui.text_muted);
    Rgb {
        r: a.r.midpoint(b.r),
        g: a.g.midpoint(b.g),
        b: a.b.midpoint(b.b),
    }
}

/// What the parts of the screen are painted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub accent: Color,
    pub background: Color,
    pub selection: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub magenta: Color,
    pub cyan: Color,
}

const TERMINAL_COLORS: Palette = Palette {
    text: Color::Reset,
    muted: Color::DarkGray,
    border: Color::DarkGray,
    accent: Color::Cyan,
    background: Color::Reset,
    selection: Color::DarkGray,
    red: Color::Red,
    green: Color::Green,
    yellow: Color::Yellow,
    magenta: Color::Magenta,
    cyan: Color::Cyan,
};

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    /// "dark", "light", or empty for the terminal's own.
    pub mode: &'static str,
    pub palette: Palette,
}

impl Theme {
    fn terminal() -> Self {
        Self {
            name: TERMINAL.to_owned(),
            mode: "",
            palette: TERMINAL_COLORS,
        }
    }

    /// `None` for something that isn't a look, or one without colours.
    fn from_look(look: LookFile, all_colors: bool) -> Option<Self> {
        if look.format != "acorn-look/1" {
            return None;
        }
        let name: String = look.name.chars().filter(|c| !c.is_control()).collect();
        let name: String = name.trim().chars().take(40).collect();
        let t = look.terminal?;
        let color = |c: Rgb| paint(c, all_colors);
        (!name.is_empty()).then(|| Self {
            name,
            mode: if look.mode == "light" {
                "light"
            } else {
                "dark"
            },
            palette: Palette {
                text: color(t.foreground),
                muted: color(look.ui.as_ref().map_or(t.ansi[8], |u| u.text_muted)),
                border: color(look.ui.as_ref().map_or(t.ansi[8], line_of)),
                accent: color(look.ui.as_ref().map_or(t.ansi[6], |u| u.accent)),
                background: color(t.background),
                selection: color(t.selection_background),
                red: color(t.ansi[1]),
                green: color(t.ansi[2]),
                yellow: color(t.ansi[3]),
                magenta: color(t.ansi[5]),
                cyan: color(t.ansi[6]),
            },
        })
    }
}

/// The colour itself, or the nearest of the 256 that older terminals know.
fn paint(c: Rgb, all_colors: bool) -> Color {
    if all_colors {
        return Color::Rgb(c.r, c.g, c.b);
    }
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let far = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
    let nearest = |v: u8| {
        (0..6u8)
            .min_by_key(|i| far(STEPS[usize::from(*i)], v))
            .unwrap_or(0)
    };
    let (r, g, b) = (nearest(c.r), nearest(c.g), nearest(c.b));
    let cube = far(STEPS[usize::from(r)], c.r)
        + far(STEPS[usize::from(g)], c.g)
        + far(STEPS[usize::from(b)], c.b);
    // 24 greys between black and white.
    let (gray, off) = (0..24u8)
        .map(|i| {
            let v = 8 + 10 * i;
            (i, far(v, c.r) + far(v, c.g) + far(v, c.b))
        })
        .min_by_key(|(_, off)| *off)
        .unwrap_or((0, u32::MAX));
    Color::Indexed(if off < cube {
        232 + gray
    } else {
        16 + 36 * r + 6 * g + b
    })
}

/// Terminals that show every colour say so. macOS Terminal doesn't, and can't.
fn shows_all_colors(env: impl Fn(&str) -> Option<String>) -> bool {
    env("COLORTERM").is_some_and(|v| v == "truecolor" || v == "24bit")
        || env("WT_SESSION").is_some()
        || env("TERM").is_some_and(|v| v.contains("kitty") || v.contains("direct"))
}

/// Settings, themes and keys, ready to use.
pub struct Prefs {
    pub settings: Settings,
    pub themes: Vec<Theme>,
    pub keymap: Keymap,
    /// `None` keeps changes for this run only.
    file: Option<PathBuf>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            themes: themes(None, true),
            keymap: Keymap::default(),
            file: None,
        }
    }
}

fn read(path: &Path, max: u64) -> std::io::Result<String> {
    let mut text = String::new();
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    file.take(max + 1).read_to_string(&mut text)?;
    if text.len() as u64 > max {
        return Err(std::io::Error::other("too large"));
    }
    Ok(text)
}

/// The terminal's own colours, the person's own looks, then those that come with Acorn.
fn themes(own: Option<&Path>, all_colors: bool) -> Vec<Theme> {
    let mut out = vec![Theme::terminal()];
    let mut files: Vec<PathBuf> = own
        .and_then(|dir| std::fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .take(MAX_LOOKS)
        .collect();
    files.sort();
    let own = files
        .iter()
        .filter_map(|p| serde_json::from_str(&read(p, MAX_LOOK).ok()?).ok());
    let bundled =
        serde_json::from_str::<LookList>(BUNDLED).map_or_else(|_| Vec::new(), |l| l.looks);
    for look in own.chain(bundled) {
        if let Some(theme) = Theme::from_look(look, all_colors)
            && !out.iter().any(|t| t.name == theme.name)
        {
            out.push(theme);
        }
    }
    out
}

impl Prefs {
    /// From the settings folder, with everything that was wrong there.
    #[must_use]
    pub fn load(folder: Option<&Path>) -> (Self, Vec<String>) {
        let all_colors = shows_all_colors(|k| std::env::var(k).ok());
        let mut prefs = Self {
            themes: themes(folder.map(|f| f.join(LOOKS_FOLDER)).as_deref(), all_colors),
            file: folder.map(|f| f.join(FILE)),
            ..Self::default()
        };
        let mut problems = Vec::new();
        let Some(path) = &prefs.file else {
            return (prefs, problems);
        };
        match read(path, MAX_SETTINGS) {
            Ok(text) => match serde_json::from_str::<Settings>(&text) {
                Ok(settings) => {
                    let (keymap, wrong) = Keymap::with(&settings.keys);
                    prefs.keymap = keymap;
                    prefs.settings = settings;
                    problems.extend(wrong);
                    let theme = &prefs.settings.theme;
                    if !prefs.themes.iter().any(|t| t.name == *theme) {
                        problems.push(format!("there is no theme \"{theme}\""));
                    }
                }
                Err(e) => {
                    problems.push(format!("{e}. Nothing is saved until that is right"));
                    prefs.file = None; // Never write over what somebody is editing.
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                problems.push(e.to_string());
                prefs.file = None;
            }
        }
        (prefs, problems)
    }

    /// Write the settings, whole or not at all.
    ///
    /// # Errors
    /// The folder or file can't be written.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        // Many people keep such files elsewhere and link to them.
        let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.clone());
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let text = serde_json::to_string_pretty(&self.settings)?;
        let part = file.with_extension("json.part");
        std::fs::write(&part, text + "\n")?;
        std::fs::rename(&part, &file)
    }

    #[must_use]
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    #[must_use]
    pub fn palette(&self) -> Palette {
        let theme = self.themes.iter().find(|t| t.name == self.settings.theme);
        let mut palette = theme.map_or(TERMINAL_COLORS, |t| t.palette);
        if !self.settings.background {
            palette.background = Color::Reset;
        }
        palette
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("acorn-tui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn all_looks_of_the_desktop_app_are_themes() {
        let count = serde_json::from_str::<Value>(BUNDLED).unwrap()["looks"]
            .as_array()
            .unwrap()
            .len();
        let all = themes(None, true);
        assert_eq!(all.len(), count + 1);
        assert!(all.iter().any(|t| t.mode == "light"));
    }

    #[test]
    fn settings_survive_and_so_does_what_this_version_does_not_know() {
        let dir = folder("settings");
        let text = r#"{"theme":"Ember","borders":"double","keys":{"quit":["x"]},"from-later":7}"#;
        std::fs::write(dir.join(FILE), text).unwrap();
        let (mut prefs, problems) = Prefs::load(Some(&dir));
        assert!(problems.is_empty(), "{problems:?}");
        prefs.settings.details = false;
        prefs.save().unwrap();
        let (again, _) = Prefs::load(Some(&dir));
        assert_eq!(again.settings, prefs.settings);
        assert_eq!(again.settings.other["from-later"], 7);
        assert_eq!(again.settings.keys["quit"], ["x"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_file_with_a_mistake_is_never_written_over() {
        let dir = folder("mistake");
        let text = "{\"theme\": \"Ember\",}";
        std::fs::write(dir.join(FILE), text).unwrap();
        let (prefs, problems) = Prefs::load(Some(&dir));
        assert!(problems[0].contains("line 1"), "{problems:?}");
        prefs.save().unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), text);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_a_link() {
        let dir = folder("link");
        let real = dir.join("dotfiles.json");
        std::fs::write(&real, "{}").unwrap();
        std::os::unix::fs::symlink(&real, dir.join(FILE)).unwrap();
        let (mut prefs, _) = Prefs::load(Some(&dir));
        prefs.settings.theme = "Moss".into();
        prefs.save().unwrap();
        assert!(dir.join(FILE).is_symlink());
        assert!(std::fs::read_to_string(real).unwrap().contains("Moss"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn own_looks_are_found_and_broken_ones_left_out() {
        let dir = folder("looks");
        let looks = dir.join(LOOKS_FOLDER);
        std::fs::create_dir_all(&looks).unwrap();
        let list: Value = serde_json::from_str(BUNDLED).unwrap();
        let mut mine = list["looks"][0].clone();
        mine["name"] = "My\u{1b}[31m own".into();
        std::fs::write(looks.join("mine.json"), mine.to_string()).unwrap();
        std::fs::write(looks.join("broken.json"), "{").unwrap();
        let before = themes(None, true).len();
        let (prefs, _) = Prefs::load(Some(&dir));
        assert_eq!(prefs.themes.len(), before + 1);
        assert_eq!(prefs.themes[1].name, "My[31m own");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_terminals_get_colours_they_know() {
        let c = |r, g, b| paint(Rgb { r, g, b }, false);
        assert_eq!(c(255, 0, 0), Color::Indexed(196));
        assert_eq!(c(0, 0, 0), Color::Indexed(16));
        assert_eq!(c(128, 128, 128), Color::Indexed(244));
        let env = |name: &'static str, value: &'static str| {
            shows_all_colors(move |k| (k == name).then(|| value.to_owned()))
        };
        assert!(env("COLORTERM", "truecolor") && env("TERM", "xterm-kitty"));
        assert!(!env("TERM", "xterm-256color"));
    }
}
