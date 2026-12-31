//! Which key does what. The cheat sheet, the hints at the bottom and the keys themselves all come
//! from this one table, so they can't disagree.

use std::collections::BTreeMap;
use std::fmt;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Connect,
    OwnWindow,
    Down,
    Up,
    PageDown,
    PageUp,
    First,
    Last,
    NextTab,
    PrevTab,
    Hosts,
    Snippets,
    Tunnels,
    Health,
    Search,
    ShowAll,
    Details,
    Themes,
    Options,
    Help,
    Lock,
    Quit,
}

pub struct Entry {
    pub action: Action,
    /// Its name in the settings file.
    pub id: &'static str,
    pub group: &'static str,
    pub what: &'static str,
    defaults: &'static [&'static str],
}

const fn entry(
    action: Action,
    id: &'static str,
    group: &'static str,
    what: &'static str,
    defaults: &'static [&'static str],
) -> Entry {
    Entry {
        action,
        id,
        group,
        what,
        defaults,
    }
}

const SERVER: &str = "Server";
const MOVE: &str = "Move";
const PAGES: &str = "Pages";
const FIND: &str = "Find";
const LOOK: &str = "Look";
const APP: &str = "Acorn";

#[rustfmt::skip] // one line for each key
pub const TABLE: [Entry; 22] = [
    entry(Action::Connect, "connect", SERVER, "Connect to the selected server", &["enter"]),
    entry(Action::OwnWindow, "own-window", SERVER, "Open it in a terminal window of its own", &["K"]),
    entry(Action::Down, "down", MOVE, "Next row", &["down", "j"]),
    entry(Action::Up, "up", MOVE, "Row before", &["up", "k"]),
    entry(Action::PageDown, "page-down", MOVE, "Ten rows down", &["pagedown", "ctrl+d"]),
    entry(Action::PageUp, "page-up", MOVE, "Ten rows up", &["pageup", "ctrl+u"]),
    entry(Action::First, "first", MOVE, "First row", &["home", "g"]),
    entry(Action::Last, "last", MOVE, "Last row", &["end", "G"]),
    entry(Action::NextTab, "next-page", PAGES, "Next page", &["tab", "right"]),
    entry(Action::PrevTab, "previous-page", PAGES, "Page before", &["shift+tab", "left"]),
    entry(Action::Hosts, "hosts", PAGES, "Hosts", &["1"]),
    entry(Action::Snippets, "snippets", PAGES, "Snippets", &["2"]),
    entry(Action::Tunnels, "tunnels", PAGES, "Tunnels", &["3"]),
    entry(Action::Health, "health", PAGES, "Health", &["4"]),
    entry(Action::Search, "search", FIND, "Search, words in any order", &["/", "ctrl+f"]),
    entry(Action::ShowAll, "show-all", FIND, "Leave the search and show everything", &["esc"]),
    entry(Action::Details, "details", LOOK, "Show or hide the details", &["p"]),
    entry(Action::Themes, "themes", LOOK, "Choose a theme", &["t"]),
    entry(Action::Options, "options", LOOK, "Options", &["o"]),
    entry(Action::Help, "help", APP, "This list of keys", &["?", "f1"]),
    entry(Action::Lock, "lock", APP, "Lock the vault and leave", &["l"]),
    entry(Action::Quit, "quit", APP, "Quit", &["q"]),
];

/// Keys that can't be changed, for the cheat sheet.
pub const FIXED: [(&str, &str, &str); 4] = [
    ("Enter", "While searching", "Keep what was found"),
    ("Esc", "While searching", "Show everything again"),
    ("Ctrl+U", "While searching", "Empty the search"),
    ("Ctrl+C", APP, "Quit, from anywhere"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    code: KeyCode,
    ctrl: bool,
    alt: bool,
}

const NAMED: [(&str, KeyCode); 15] = [
    ("enter", KeyCode::Enter),
    ("esc", KeyCode::Esc),
    ("tab", KeyCode::Tab),
    ("shift+tab", KeyCode::BackTab),
    ("space", KeyCode::Char(' ')),
    ("backspace", KeyCode::Backspace),
    ("delete", KeyCode::Delete),
    ("up", KeyCode::Up),
    ("down", KeyCode::Down),
    ("left", KeyCode::Left),
    ("right", KeyCode::Right),
    ("pageup", KeyCode::PageUp),
    ("pagedown", KeyCode::PageDown),
    ("home", KeyCode::Home),
    ("end", KeyCode::End),
];

impl Key {
    /// Windows reports AltGr as Ctrl and Alt. A character typed with it is just that character.
    #[must_use]
    pub fn from_event(e: KeyEvent) -> Self {
        let ctrl = e.modifiers.contains(KeyModifiers::CONTROL);
        let alt = e.modifiers.contains(KeyModifiers::ALT);
        let alt_gr = ctrl && alt && matches!(e.code, KeyCode::Char(_));
        Self {
            code: e.code,
            ctrl: ctrl && !alt_gr,
            alt: alt && !alt_gr,
        }
    }

    /// `ctrl+f`, `alt+x`, `K`, `f5`, `pagedown`. A capital letter is typed with Shift.
    fn parse(text: &str) -> Option<Self> {
        let (mut rest, mut ctrl, mut alt) = (text, false, false);
        loop {
            // "+" itself is a key as well.
            if let Some(r) = rest.strip_prefix("ctrl+").filter(|r| !r.is_empty()) {
                (rest, ctrl) = (r, true);
            } else if let Some(r) = rest.strip_prefix("alt+").filter(|r| !r.is_empty()) {
                (rest, alt) = (r, true);
            } else {
                break;
            }
        }
        let named = NAMED.iter().find(|(name, _)| *name == rest);
        let code = if let Some((_, code)) = named {
            *code
        } else if let Some(n) = rest.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
            KeyCode::F((1..=12).contains(&n).then_some(n)?)
        } else {
            let mut chars = rest.chars();
            let c = chars.next().filter(|c| !c.is_control())?;
            chars.next().is_none().then_some(KeyCode::Char(c))?
        };
        Some(Self { code, ctrl, alt })
    }

    #[must_use]
    pub fn is_char(self) -> Option<char> {
        match self.code {
            KeyCode::Char(c) if !self.ctrl && !self.alt => Some(c),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_ctrl(self, c: char) -> bool {
        self.ctrl && !self.alt && self.code == KeyCode::Char(c)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        match self.code {
            KeyCode::Char(' ') => f.write_str("Space"),
            KeyCode::Char(c) if self.ctrl => write!(f, "{}", c.to_uppercase()),
            KeyCode::Char(c) => write!(f, "{c}"),
            KeyCode::F(n) => write!(f, "F{n}"),
            KeyCode::Up => f.write_str("↑"),
            KeyCode::Down => f.write_str("↓"),
            KeyCode::Left => f.write_str("←"),
            KeyCode::Right => f.write_str("→"),
            KeyCode::PageUp => f.write_str("PgUp"),
            KeyCode::PageDown => f.write_str("PgDn"),
            KeyCode::BackTab => f.write_str("Shift+Tab"),
            other => write!(f, "{other}"),
        }
    }
}

/// The keys of every action, in the order of [`TABLE`].
#[derive(Clone, Debug)]
pub struct Keymap(Vec<(Action, Vec<Key>)>);

impl Default for Keymap {
    fn default() -> Self {
        Self(
            TABLE
                .iter()
                .map(|e| {
                    let keys = e.defaults.iter().filter_map(|k| Key::parse(k)).collect();
                    (e.action, keys)
                })
                .collect(),
        )
    }
}

impl Keymap {
    /// The defaults with a person's own keys, and what was wrong with those. Own keys replace the
    /// ones an action had, and are taken away from any other action that had them by default.
    #[must_use]
    pub fn with(own: &BTreeMap<String, Vec<String>>) -> (Self, Vec<String>) {
        let mut map = Self::default();
        let mut problems = Vec::new();
        let mut taken: Vec<(Key, &str)> = Vec::new();
        let mut changed = Vec::new();
        for (id, names) in own {
            let Some(entry) = TABLE.iter().find(|e| e.id == id) else {
                problems.push(format!("there is no action \"{id}\""));
                continue;
            };
            let mut keys = Vec::new();
            for name in names {
                let Some(key) = Key::parse(name) else {
                    problems.push(format!("\"{name}\" isn't a key"));
                    continue;
                };
                if let Some((_, other)) = taken.iter().find(|(k, _)| *k == key) {
                    problems.push(format!("{key} is used for {other} and {id}"));
                    continue;
                }
                taken.push((key, entry.id));
                keys.push(key);
            }
            // Nothing but mistakes: keep the action within reach.
            if !keys.is_empty() || names.is_empty() {
                changed.push((entry.action, keys));
            }
        }
        for (action, keys) in &mut map.0 {
            if let Some((_, own)) = changed.iter().find(|(a, _)| a == action) {
                keys.clone_from(own);
            } else {
                keys.retain(|k| !taken.iter().any(|(t, _)| t == k));
            }
        }
        (map, problems)
    }

    #[must_use]
    pub fn action(&self, key: Key) -> Option<Action> {
        let found = self.0.iter().find(|(_, keys)| keys.contains(&key));
        found.map(|(action, _)| *action)
    }

    fn keys(&self, action: Action) -> &[Key] {
        let found = self.0.iter().find(|(a, _)| *a == action);
        found.map_or(&[], |(_, keys)| keys)
    }

    /// `↓ j`, or nothing if the action has no key.
    #[must_use]
    pub fn label(&self, action: Action) -> String {
        let keys: Vec<String> = self.keys(action).iter().map(Key::to_string).collect();
        keys.join(" ")
    }

    /// The first key, for a short hint.
    #[must_use]
    pub fn short(&self, action: Action) -> Option<String> {
        self.keys(action).first().map(Key::to_string)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn own(pairs: &[(&str, &[&str])]) -> BTreeMap<String, Vec<String>> {
        pairs
            .iter()
            .map(|(id, keys)| {
                let keys = keys.iter().map(|k| (*k).to_owned()).collect();
                ((*id).to_owned(), keys)
            })
            .collect()
    }
    fn key(text: &str) -> Key {
        Key::parse(text).unwrap()
    }

    #[test]
    fn every_default_is_a_key_and_no_two_actions_share_one() {
        let mut seen = Vec::new();
        for e in &TABLE {
            assert!(!e.defaults.is_empty(), "{}", e.id);
            for k in e.defaults {
                let k = Key::parse(k).unwrap_or_else(|| panic!("{k}"));
                assert!(!seen.contains(&k), "{k}");
                seen.push(k);
            }
            assert_eq!(TABLE.iter().filter(|o| o.id == e.id).count(), 1);
        }
    }

    #[test]
    fn own_keys_replace_the_defaults_and_win_over_them() {
        let (map, problems) = Keymap::with(&own(&[("quit", &["ctrl+q", "j"]), ("lock", &[])]));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(map.action(key("ctrl+q")), Some(Action::Quit));
        assert_eq!(map.action(key("j")), Some(Action::Quit));
        assert_eq!(map.action(key("q")), None);
        assert_eq!(map.label(Action::Down), "↓");
        assert_eq!(map.short(Action::Lock), None);
    }

    #[test]
    fn mistakes_are_named_and_never_take_an_action_away() {
        let (map, problems) = Keymap::with(&own(&[
            ("quit", &["hyper+q"]),
            ("fly", &["x"]),
            ("lock", &["x"]),
            ("themes", &["x", "T"]),
        ]));
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert_eq!(map.action(key("q")), Some(Action::Quit));
        assert_eq!(map.action(key("x")), Some(Action::Lock));
        assert_eq!(map.action(key("T")), Some(Action::Themes));
    }

    #[test]
    fn odd_keys_are_read() {
        assert_eq!(key("+").to_string(), "+");
        assert_eq!(key("ctrl++").to_string(), "Ctrl++");
        assert_eq!(key("f12").to_string(), "F12");
        assert_eq!(key("f").to_string(), "f");
        for bad in ["", "f13", "ab", "\n", "Enter now"] {
            assert_eq!(Key::parse(bad), None, "{bad:?}");
        }
    }
}
