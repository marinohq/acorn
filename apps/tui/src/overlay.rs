//! The windows over the list: the cheat sheet, the themes and the options.

use crossterm::event::KeyCode;

use crate::app::{TuiApp, has_all};
use crate::keys::{Action, FIXED, Key, TABLE};

/// A list to type into, as in `fzf`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picker {
    pub query: String,
    pub selected: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Overlay {
    Help(Picker),
    /// `before` comes back with Esc.
    Themes {
        picker: Picker,
        before: String,
    },
    Options {
        selected: usize,
    },
}

/// One line of the cheat sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpRow {
    pub group: &'static str,
    pub keys: String,
    pub what: &'static str,
    /// Enter does it. Nothing for keys that only work somewhere else.
    pub action: Option<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    Theme,
    Borders,
    Background,
    Details,
    Hints,
}

impl Opt {
    pub const ALL: [Self; 5] = [
        Self::Theme,
        Self::Borders,
        Self::Background,
        Self::Details,
        Self::Hints,
    ];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Theme => "Theme",
            Self::Borders => "Borders",
            Self::Background => "Theme's background",
            Self::Details => "Details beside the list",
            Self::Hints => "Keys at the bottom",
        }
    }
}

fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

impl TuiApp {
    /// The cheat sheet, narrowed to what was typed.
    #[must_use]
    pub fn help_rows(&self, query: &str) -> Vec<HelpRow> {
        let words = words(query);
        let table = TABLE.iter().map(|e| {
            let keys = self.prefs.keymap.label(e.action);
            HelpRow {
                group: e.group,
                keys: if keys.is_empty() { "–".into() } else { keys },
                what: e.what,
                action: Some(e.action),
            }
        });
        let fixed = FIXED.iter().map(|(keys, group, what)| HelpRow {
            group,
            keys: (*keys).to_owned(),
            what,
            action: None,
        });
        let mut rows: Vec<HelpRow> = table
            .chain(fixed)
            .filter(|r| has_all(&words, &[r.group, &r.keys, r.what]))
            .collect();
        // Groups stay together, in the order in which they first appear.
        let order: Vec<&str> = rows.iter().map(|r| r.group).collect();
        rows.sort_by_key(|r| order.iter().position(|g| *g == r.group));
        rows
    }

    /// Places of the themes that fit what was typed.
    #[must_use]
    pub fn theme_rows(&self, query: &str) -> Vec<usize> {
        let words = words(query);
        let fits = |i: &usize| {
            let t = &self.prefs.themes[*i];
            has_all(&words, &[&t.name, t.mode])
        };
        (0..self.prefs.themes.len()).filter(fits).collect()
    }

    pub fn open_themes(&mut self) {
        let before = self.prefs.settings.theme.clone();
        let at = self.prefs.themes.iter().position(|t| t.name == before);
        self.overlay = Some(Overlay::Themes {
            picker: Picker {
                query: String::new(),
                selected: at.unwrap_or(0),
            },
            before,
        });
    }

    /// Save, and say so only if that didn't work.
    fn keep(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.status_message = format!("These settings last until you quit: {e}");
        }
    }

    #[must_use]
    pub fn option_value(&self, option: Opt) -> String {
        let s = &self.prefs.settings;
        let on = |v: bool| if v { "On" } else { "Off" }.to_owned();
        match option {
            Opt::Theme => s.theme.clone(),
            Opt::Borders => s.borders.name().to_owned(),
            Opt::Background => on(s.background),
            Opt::Details => on(s.details),
            Opt::Hints => on(s.hints),
        }
    }

    fn change_option(&mut self, option: Opt, by: isize) {
        let s = &mut self.prefs.settings;
        match option {
            Opt::Theme => {
                let len = self.prefs.themes.len();
                let at = self.prefs.themes.iter().position(|t| t.name == s.theme);
                let next = (at.unwrap_or(0) + len).saturating_add_signed(by) % len;
                s.theme.clone_from(&self.prefs.themes[next].name);
            }
            Opt::Borders => s.borders = s.borders.step(by),
            Opt::Background => s.background = !s.background,
            Opt::Details => s.details = !s.details,
            Opt::Hints => s.hints = !s.hints,
        }
        self.keep();
    }

    pub fn toggle_details(&mut self) {
        self.change_option(Opt::Details, 1);
    }

    /// A key while a window is open. Gives back what the cheat sheet was asked to do.
    pub fn overlay_key(&mut self, code: KeyCode, key: Key) -> Option<Action> {
        let mut overlay = self.overlay.take()?;
        match &mut overlay {
            Overlay::Options { selected } => {
                let option = Opt::ALL[*selected];
                let last = Opt::ALL.len() - 1;
                match code {
                    KeyCode::Down | KeyCode::Char('j') => *selected = (*selected + 1) % (last + 1),
                    KeyCode::Up | KeyCode::Char('k') => {
                        *selected = selected.checked_sub(1).unwrap_or(last);
                    }
                    KeyCode::Enter if option == Opt::Theme => {
                        self.open_themes();
                        return None;
                    }
                    KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ' | 'l') => {
                        self.change_option(option, 1);
                    }
                    KeyCode::Left | KeyCode::Char('h') => self.change_option(option, -1),
                    KeyCode::Esc | KeyCode::Char('q') => return None,
                    _ if self.prefs.keymap.action(key) == Some(Action::Options) => return None,
                    _ => {}
                }
            }
            Overlay::Help(picker) => {
                let rows = self.help_rows(&picker.query);
                match code {
                    KeyCode::Esc => return None,
                    KeyCode::Enter => return rows.get(picker.selected).and_then(|r| r.action),
                    // The key that opened it closes it, unless it is being typed into.
                    _ if picker.query.is_empty()
                        && self.prefs.keymap.action(key) == Some(Action::Help) =>
                    {
                        return None;
                    }
                    _ => {
                        if type_or_move(picker, code, key, rows.len()) {
                            picker.selected = 0;
                        }
                    }
                }
            }
            Overlay::Themes { picker, before } => {
                match code {
                    KeyCode::Esc => {
                        self.prefs.settings.theme.clone_from(before);
                        return None;
                    }
                    KeyCode::Enter => {
                        self.keep();
                        return None;
                    }
                    _ => {
                        let len = self.theme_rows(&picker.query).len();
                        if type_or_move(picker, code, key, len) {
                            picker.selected = 0;
                        }
                    }
                }
                // Worn while choosing. With nothing found, the last one stays on.
                if let Some(at) = self.theme_rows(&picker.query).get(picker.selected) {
                    let name = self.prefs.themes[*at].name.clone();
                    self.prefs.settings.theme = name;
                }
            }
        }
        self.overlay = Some(overlay);
        None
    }
}

/// Whether the text changed.
fn type_or_move(picker: &mut Picker, code: KeyCode, key: Key, len: usize) -> bool {
    let last = len.saturating_sub(1);
    let at = picker.selected.min(last);
    match code {
        KeyCode::Down | KeyCode::Tab => picker.selected = if at == last { 0 } else { at + 1 },
        KeyCode::Up | KeyCode::BackTab => picker.selected = at.checked_sub(1).unwrap_or(last),
        KeyCode::PageDown => picker.selected = (at + 10).min(last),
        KeyCode::PageUp => picker.selected = at.saturating_sub(10),
        KeyCode::Home => picker.selected = 0,
        KeyCode::End => picker.selected = last,
        KeyCode::Backspace => return picker.query.pop().is_some(),
        _ if key.is_ctrl('u') => {
            picker.query.clear();
            return true;
        }
        _ => {
            if let Some(c) = key.is_char() {
                picker.query.push(c);
                return true;
            }
        }
    }
    false
}
