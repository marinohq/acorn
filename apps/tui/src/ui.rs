//! Ratatui UI rendering for `acorn-tui`.

use std::ops::Range;

use core_domain::{Environment, HealthSeverity, Host, TunnelKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{ActiveTab, TuiApp};
use crate::keys::Action;
use crate::overlay::{Opt, Overlay, Picker};
use crate::prefs::Palette;

/// Below this the details would squeeze the list.
const WIDTH_FOR_DETAILS: u16 = 96;

const BOLD: Modifier = Modifier::BOLD;

/// Render the full interactive TUI frame.
pub fn draw(frame: &mut Frame<'_>, app: &TuiApp) {
    let p = app.prefs.palette();
    let paint = Style::new().fg(p.text).bg(p.background);
    frame.render_widget(Block::new().style(paint), frame.area());

    let [tabs, search, body, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Min(5),
        Constraint::Length(2),
    ])
    .areas(frame.area());
    draw_tabs(frame, tabs, app, p);
    draw_search(frame, search, app, p);

    let beside = app.prefs.settings.details && body.width >= WIDTH_FOR_DETAILS;
    if beside {
        let halves = [Constraint::Fill(3), Constraint::Fill(2)];
        let [list, details] = Layout::horizontal(halves).areas(body);
        draw_list(frame, list, app, p);
        let text = Paragraph::new(details_of(app, p)).wrap(Wrap { trim: false });
        frame.render_widget(text.block(block(app, p, " Details ")), details);
    } else {
        draw_list(frame, body, app, p);
    }
    draw_footer(frame, footer, app, p);
    match &app.overlay {
        Some(Overlay::Help(picker)) => draw_help(frame, app, p, picker),
        Some(Overlay::Themes { picker, .. }) => draw_themes(frame, app, p, picker),
        Some(Overlay::Options { selected }) => draw_options(frame, app, p, *selected),
        None => {}
    }
}

fn block<'a>(app: &TuiApp, p: Palette, title: &'a str) -> Block<'a> {
    Block::bordered()
        .border_type(app.prefs.settings.borders.kind())
        .border_style(Style::new().fg(p.border))
        .title(Span::styled(title, Style::new().fg(p.text)))
}

fn draw_tabs(frame: &mut Frame<'_>, area: Rect, app: &TuiApp, p: Palette) {
    let mut line = Vec::new();
    for tab in ActiveTab::ALL {
        let count = match tab {
            ActiveTab::Hosts => app.hosts.len(),
            ActiveTab::Snippets => app.snippets.len(),
            ActiveTab::Tunnels => app.tunnels.len(),
            ActiveTab::Health => app.health.findings.len(),
        };
        let on = tab == app.tab;
        let name = if on {
            Style::new().fg(p.accent).add_modifier(BOLD)
        } else {
            Style::new().fg(p.text)
        };
        line.push(Span::raw(if line.is_empty() { " " } else { "   " }));
        line.push(Span::styled(tab.title(), name));
        line.push(Span::styled(
            format!(" ({count})"),
            if on { name } else { Style::new().fg(p.muted) },
        ));
    }
    let block = block(app, p, " Acorn SSH ");
    frame.render_widget(Paragraph::new(Line::from(line)).block(block), area);
}

fn draw_search(frame: &mut Frame<'_>, area: Rect, app: &TuiApp, p: Palette) {
    let hint = |action| app.prefs.keymap.short(action).unwrap_or_default();
    let (title, border) = if app.searching {
        (" Search (Enter: keep, Esc: show all) ".to_owned(), p.accent)
    } else if app.search_query.is_empty() {
        (format!(" Search ({}) ", hint(Action::Search)), p.border)
    } else {
        (
            format!(" Search ({}: show all) ", hint(Action::ShowAll)),
            p.accent,
        )
    };
    let count = format!(" {} ", app.current_len());
    let block = block(app, p, "")
        .title(Span::styled(
            title,
            Style::new().fg(if app.searching { p.accent } else { p.muted }),
        ))
        .title_top(Line::styled(count, Style::new().fg(p.muted)).right_aligned())
        .border_style(Style::new().fg(border));
    frame.render_widget(
        typed(&app.search_query, app.searching, p).block(block),
        area,
    );
}

/// What was typed, with a cursor while it can go on.
fn typed(text: &str, open: bool, p: Palette) -> Paragraph<'static> {
    let mut line = vec![Span::raw(format!(" {text}"))];
    if open {
        line.push(Span::styled("▏", Style::new().fg(p.accent)));
    }
    Paragraph::new(Line::from(line))
}

/// `text` with every place underlined that the search found, as `fzf` does.
fn found(text: &str, words: &[String], base: Style, p: Palette) -> Vec<Span<'static>> {
    let lower = text.to_lowercase();
    // Lowercase can change the length of a few letters; then nothing is marked.
    if words.is_empty() || lower.len() != text.len() {
        return vec![Span::styled(text.to_owned(), base)];
    }
    let mut hit = vec![false; text.len()];
    for word in words {
        for (at, w) in lower.match_indices(word.as_str()) {
            hit[at..at + w.len()].fill(true);
        }
    }
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut part = String::new();
    let mut marked = false;
    let style = |on| {
        if on {
            base.fg(p.accent).add_modifier(Modifier::UNDERLINED)
        } else {
            base
        }
    };
    for (at, c) in text.char_indices() {
        if hit[at] != marked && !part.is_empty() {
            out.push(Span::styled(std::mem::take(&mut part), style(marked)));
        }
        marked = hit[at];
        part.push(c);
    }
    out.push(Span::styled(part, style(marked)));
    out
}

/// Spaces up to a column, at least one.
fn pad(text: &str, to: usize) -> Span<'static> {
    let width = Span::raw(text).width();
    Span::raw(" ".repeat(to.saturating_sub(width).max(1)))
}

/// The rows on screen: as far down as the selected one needs. Only these are built.
fn rows_shown(selected: usize, len: usize, area: Rect) -> (Range<usize>, ListState) {
    let height = usize::from(area.height.saturating_sub(2)); // the border
    let selected = selected.min(len.saturating_sub(1));
    let from = (selected + 1).saturating_sub(height).min(len);
    let state =
        ListState::default().with_selected((len > 0).then(|| selected.saturating_sub(from)));
    (from..len.min(from + height), state)
}

fn environment_color(env: &Environment, p: Palette) -> Color {
    match env {
        Environment::Prod => p.red,
        Environment::Staging => p.yellow,
        Environment::Dev => p.green,
        Environment::None => p.muted,
        Environment::Custom(c) => c.color().parse().unwrap_or(p.cyan),
    }
}

fn severity(s: HealthSeverity, p: Palette) -> (&'static str, Color) {
    match s {
        HealthSeverity::Critical => ("[CRIT]", p.red),
        HealthSeverity::Warning => ("[WARN]", p.yellow),
        HealthSeverity::Info => ("[INFO]", p.cyan),
    }
}

fn address(h: &Host) -> String {
    let user = h.username.as_ref().map(|u| format!("{}@", u.as_str()));
    format!(
        "{}{}:{}",
        user.unwrap_or_default(),
        h.hostname.as_str(),
        h.port.get()
    )
}

fn draw_list(frame: &mut Frame<'_>, area: Rect, app: &TuiApp, p: Palette) {
    let (shown, mut state) = rows_shown(app.selected, app.current_len(), area);
    let words = app.search_words();
    let name = |color| Style::new().fg(color).add_modifier(BOLD);
    let muted = Style::new().fg(p.muted);
    let mut lines: Vec<Line<'_>> = match app.tab {
        ActiveTab::Hosts => app.filtered_hosts()[shown]
            .iter()
            .map(|(_, h)| {
                let badge = TuiApp::env_badge(&h.environment);
                let color = environment_color(&h.environment, p);
                let mut line = vec![Span::styled(format!("{badge:6} "), name(color))];
                line.extend(found(h.label.as_str(), &words, name(p.text), p));
                line.push(pad(h.label.as_str(), 23));
                line.extend(found(&address(h), &words, Style::new(), p));
                if !h.jump_hosts.is_empty() {
                    line.push(Span::styled(
                        format!(" [jump:{}]", h.jump_hosts.len()),
                        muted,
                    ));
                }
                Line::from(line)
            })
            .collect(),
        ActiveTab::Snippets => app.filtered_snippets()[shown]
            .iter()
            .map(|(_, s)| {
                let mut line = found(s.label.as_str(), &words, name(p.cyan), p);
                line.push(pad(s.label.as_str(), 25));
                let first = s.command.lines().next().unwrap_or("");
                line.extend(found(first, &words, Style::new(), p));
                Line::from(line)
            })
            .collect(),
        ActiveTab::Tunnels => app.filtered_tunnels()[shown]
            .iter()
            .map(|(_, t)| {
                let mut line = found(t.label.as_str(), &words, name(p.magenta), p);
                line.push(pad(t.label.as_str(), 25));
                line.extend(found(&t.kind.summary(), &words, Style::new(), p));
                Line::from(line)
            })
            .collect(),
        ActiveTab::Health => app.health.findings[shown]
            .iter()
            .map(|f| {
                let (tag, color) = severity(f.severity, p);
                Line::from(vec![
                    Span::styled(format!("{tag} "), name(color)),
                    Span::raw(f.message.as_str()),
                ])
            })
            .collect(),
    };
    if lines.is_empty() {
        lines.push(match app.tab {
            ActiveTab::Health => {
                Line::styled(" ✓ All vault checks passed", Style::new().fg(p.green))
            }
            _ if words.is_empty() => Line::styled(" Nothing here yet", muted),
            _ => Line::styled(" Nothing found", muted),
        });
    }
    let title = match app.tab {
        ActiveTab::Hosts => " Hosts ",
        ActiveTab::Snippets => " Snippets ",
        ActiveTab::Tunnels => " Port forwarding ",
        ActiveTab::Health => " Vault health ",
    };
    let items = lines.into_iter().map(ListItem::new);
    frame.render_stateful_widget(list(items, p).block(block(app, p, title)), area, &mut state);
}

fn list<'a>(items: impl Iterator<Item = ListItem<'a>>, p: Palette) -> List<'a> {
    List::new(items)
        .highlight_style(Style::new().bg(p.selection))
        .highlight_symbol("▶ ")
}

/// Everything about the selected row.
fn details_of(app: &TuiApp, p: Palette) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    let title = |text: &str, color| {
        Line::styled(text.to_owned(), Style::new().fg(color).add_modifier(BOLD))
    };
    let fact = |name: &str, value: String| {
        Line::from(vec![
            Span::styled(format!("{name:<13}"), Style::new().fg(p.muted)),
            Span::raw(value),
        ])
    };
    let label_of = |id| {
        let host = app.hosts.iter().find(|(m, _)| m.id == id);
        host.map_or_else(|| "a deleted host".to_owned(), |(_, h)| h.label.to_string())
    };
    match app.tab {
        ActiveTab::Hosts => {
            let hosts = app.filtered_hosts();
            let Some((_, h)) = hosts.get(app.selected) else {
                return out;
            };
            out.push(title(h.label.as_str(), p.accent));
            if let Some(env) = h.environment.name() {
                let color = environment_color(&h.environment, p);
                out.push(Line::styled(env.to_owned(), Style::new().fg(color)));
            }
            out.push(Line::default());
            out.push(fact("Address", h.hostname.to_string()));
            for other in &h.other_addresses {
                out.push(fact("Also at", other.to_string()));
            }
            out.push(fact("Port", h.port.get().to_string()));
            if let Some(user) = &h.username {
                out.push(fact("User", user.to_string()));
            }
            let signs_in = if h.credential.is_some() {
                "Saved in the vault"
            } else {
                "Agent, or asks"
            };
            out.push(fact("Signs in", signs_in.to_owned()));
            if !h.jump_hosts.is_empty() {
                let way: Vec<String> = h.jump_hosts.iter().map(|id| label_of(*id)).collect();
                out.push(fact("Through", way.join(" → ")));
            }
            if let Some(device) = h.uplink {
                let port = h.uplink_port.as_ref().map(|p| format!(", port {p}"));
                let place = format!("{}{}", label_of(device), port.unwrap_or_default());
                out.push(fact("Plugged into", place));
            }
            if let Some(name) = &h.tmux_auto_attach {
                out.push(fact("tmux", name.clone()));
            }
            if !h.tags.is_empty() {
                let tags: Vec<&str> = h.tags.iter().map(|t| t.as_str()).collect();
                out.push(fact("Tags", tags.join(", ")));
            }
            if let Some(notes) = &h.notes {
                out.push(Line::default());
                out.extend(notes.lines().map(|l| Line::raw(l.to_owned())));
            }
        }
        ActiveTab::Snippets => {
            let snippets = app.filtered_snippets();
            let Some((_, s)) = snippets.get(app.selected) else {
                return out;
            };
            out.push(title(s.label.as_str(), p.cyan));
            out.extend(s.description.as_ref().map(|d| Line::raw(d.clone())));
            out.push(Line::default());
            out.extend(s.command.lines().map(|l| Line::raw(l.to_owned())));
            let asks = s.placeholders();
            if !asks.is_empty() {
                out.push(Line::default());
                out.push(fact("Asks for", asks.join(", ")));
            }
        }
        ActiveTab::Tunnels => {
            let tunnels = app.filtered_tunnels();
            let Some((_, t)) = tunnels.get(app.selected) else {
                return out;
            };
            out.push(title(t.label.as_str(), p.magenta));
            out.push(Line::raw(match t.kind {
                TunnelKind::Local { .. } => "A port here leads to the server's side",
                TunnelKind::Remote { .. } => "A port on the server leads here",
                TunnelKind::Dynamic { .. } => "A SOCKS proxy through the server",
            }));
            out.push(Line::default());
            out.push(fact("Way", t.kind.summary()));
            out.push(fact("Through", label_of(t.host_id)));
            if t.auto_start {
                out.push(fact("Starts", "When you connect".to_owned()));
            }
            out.extend(
                t.notes
                    .iter()
                    .flat_map(|n| n.lines())
                    .map(|l| Line::raw(l.to_owned())),
            );
        }
        ActiveTab::Health => {
            if let Some(f) = app.health.findings.get(app.selected) {
                let (tag, color) = severity(f.severity, p);
                out.push(title(tag, color));
                out.push(Line::raw(f.message.clone()));
            }
        }
    }
    out
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, app: &TuiApp, p: Palette) {
    let mut first = vec![Span::raw(" ")];
    if !app.status_message.is_empty() {
        first.push(Span::raw(app.status_message.as_str()));
    } else if app.prefs.settings.hints {
        for (action, what) in [
            (Action::Connect, "connect"),
            (Action::Search, "search"),
            (Action::NextTab, "next page"),
            (Action::Help, "all keys"),
            (Action::Themes, "themes"),
            (Action::Options, "options"),
            (Action::Quit, "quit"),
        ] {
            let Some(key) = app.prefs.keymap.short(action) else {
                continue;
            };
            first.push(Span::styled(
                key,
                Style::new().fg(p.accent).add_modifier(BOLD),
            ));
            first.push(Span::styled(
                format!(" {what}   "),
                Style::new().fg(p.muted),
            ));
        }
    }
    let terminals = format!(" Terminals: {}", app.detected_terminals.join(", "));
    let second = Line::styled(terminals, Style::new().fg(p.muted));
    frame.render_widget(Paragraph::new(vec![Line::from(first), second]), area);
}

/// An empty window in the middle, over everything else.
fn window(
    frame: &mut Frame<'_>,
    app: &TuiApp,
    p: Palette,
    title: &str,
    width: u16,
    height: u16,
) -> Rect {
    let area = frame.area();
    let (width, height) = (width.min(area.width), height.min(area.height));
    let at = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, at);
    let block = block(app, p, title)
        .border_style(Style::new().fg(p.accent))
        .style(Style::new().fg(p.text).bg(p.background));
    let inside = block.inner(at);
    frame.render_widget(block, at);
    inside
}

/// A line to type into, the rows, and what the keys do.
fn draw_picker(
    frame: &mut Frame<'_>,
    inside: Rect,
    p: Palette,
    query: &str,
    rows: Vec<Line<'_>>,
    selected: Option<usize>,
    foot: &str,
) {
    let parts = [
        Constraint::Length(2),
        Constraint::Min(1),
        Constraint::Length(1),
    ];
    let [top, middle, bottom] = Layout::vertical(parts).areas(inside);
    if query.is_empty() {
        let hint = Line::styled(" Type to search", Style::new().fg(p.muted));
        frame.render_widget(hint, top);
    } else {
        frame.render_widget(typed(query, true, p), top);
    }
    if rows.is_empty() {
        frame.render_widget(
            Line::styled(" Nothing found", Style::new().fg(p.muted)),
            middle,
        );
    }
    let mut state = ListState::default().with_selected(selected);
    let items = rows.into_iter().map(ListItem::new);
    frame.render_stateful_widget(list(items, p), middle, &mut state);
    frame.render_widget(
        Line::styled(format!(" {foot}"), Style::new().fg(p.muted)),
        bottom,
    );
}

fn draw_help(frame: &mut Frame<'_>, app: &TuiApp, p: Palette, picker: &Picker) {
    let rows = app.help_rows(&picker.query);
    let words: Vec<String> = picker
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let mut lines = Vec::new();
    let mut selected = None;
    for (i, row) in rows.iter().enumerate() {
        if i == 0 || rows[i - 1].group != row.group {
            lines.push(Line::styled(row.group, Style::new().fg(p.muted)));
        }
        if i == picker.selected {
            selected = Some(lines.len());
        }
        let mut line = vec![Span::raw("  ")];
        line.extend(found(
            &row.keys,
            &words,
            Style::new().fg(p.accent).add_modifier(BOLD),
            p,
        ));
        line.push(pad(&row.keys, 16));
        line.extend(found(row.what, &words, Style::new(), p));
        lines.push(Line::from(line));
    }
    // Two for the border, two for the search, one for the hints.
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .max(3)
        .saturating_add(5);
    let inside = window(frame, app, p, " Keys ", 66, height);
    draw_picker(
        frame,
        inside,
        p,
        &picker.query,
        lines,
        selected,
        "Enter: do it   Esc: close",
    );
}

fn draw_themes(frame: &mut Frame<'_>, app: &TuiApp, p: Palette, picker: &Picker) {
    let words: Vec<String> = picker
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let rows = app.theme_rows(&picker.query);
    let lines: Vec<Line<'_>> = rows
        .iter()
        .map(|i| {
            let theme = &app.prefs.themes[*i];
            let c = theme.palette;
            let mut line = found(&theme.name, &words, Style::new(), p);
            line.push(pad(&theme.name, 24));
            line.push(Span::styled(
                format!("{:<6}", theme.mode),
                Style::new().fg(p.muted),
            ));
            // On the theme's own background, so light and dark can be told apart.
            for color in [c.accent, c.red, c.yellow, c.green, c.cyan, c.magenta] {
                line.push(Span::styled(" ●", Style::new().fg(color).bg(c.background)));
            }
            line.push(Span::styled(" ", Style::new().bg(c.background)));
            Line::from(line)
        })
        .collect();
    let height = u16::try_from(app.prefs.themes.len())
        .unwrap_or(u16::MAX)
        .saturating_add(5);
    let inside = window(frame, app, p, " Themes ", 52, height.min(20));
    let selected = (!rows.is_empty()).then_some(picker.selected);
    let foot = "Enter: keep   Esc: as before";
    draw_picker(frame, inside, p, &picker.query, lines, selected, foot);
}

fn draw_options(frame: &mut Frame<'_>, app: &TuiApp, p: Palette, selected: usize) {
    let inside = window(frame, app, p, " Options ", 62, 11);
    let parts = [Constraint::Length(6), Constraint::Min(1)];
    let [top, bottom] = Layout::vertical(parts).areas(inside);
    let items = Opt::ALL.into_iter().map(|o| {
        ListItem::new(Line::from(vec![
            Span::raw(o.title()),
            pad(o.title(), 28),
            Span::styled("‹ ", Style::new().fg(p.muted)),
            Span::styled(
                app.option_value(o),
                Style::new().fg(p.accent).add_modifier(BOLD),
            ),
            Span::styled(" ›", Style::new().fg(p.muted)),
        ]))
    });
    let mut state = ListState::default().with_selected(Some(selected));
    frame.render_stateful_widget(list(items, p), top, &mut state);
    let file = app.prefs.file().map(|f| f.display().to_string());
    let muted = Style::new().fg(p.muted);
    let foot = vec![
        Line::styled(" ← →: change   Esc: close   Keys can be changed in", muted),
        Line::styled(
            format!(" {}", file.unwrap_or_else(|| "tui.json".into())),
            muted,
        ),
    ];
    frame.render_widget(Paragraph::new(foot).wrap(Wrap { trim: false }), bottom);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn area(height: u16) -> Rect {
        Rect::new(0, 0, 80, height)
    }

    /// Found on a picture: with a few terminals installed, "q: quit" was cut off.
    #[test]
    fn the_keys_fit_in_a_window_of_100_columns() {
        let mut app = TuiApp::from_index(&core_store::VaultIndex::default());
        app.detected_terminals = ["Kitty", "tmux", "WezTerm", "System terminal"]
            .map(String::from)
            .to_vec();
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 24)).unwrap();
        terminal.draw(|f| draw(f, &app)).unwrap();
        let screen = terminal.backend().to_string();
        assert!(screen.contains("q quit"), "{screen}");
        assert!(screen.contains("System terminal"), "{screen}");
    }

    #[test]
    fn only_the_rows_on_screen_are_built() {
        for selected in [0, 3, 500, 999] {
            let (rows, state) = rows_shown(selected, 1000, area(12));
            assert_eq!(rows.len(), 10);
            assert!(rows.contains(&selected));
            assert_eq!(rows.start + state.selected().unwrap(), selected);
        }
        assert_eq!(rows_shown(9, 1000, area(12)).0, 0..10);
        assert_eq!(rows_shown(10, 1000, area(12)).0, 1..11);
    }

    #[test]
    fn short_and_empty_lists_and_tiny_windows_are_fine() {
        assert_eq!(rows_shown(7, 3, area(12)).0, 0..3);
        assert_eq!(rows_shown(7, 3, area(12)).1.selected(), Some(2));
        assert_eq!(rows_shown(0, 0, area(12)), (0..0, ListState::default()));
        assert!(rows_shown(5, 9, area(1)).0.is_empty());
    }

    fn screen(app: &TuiApp, width: u16, height: u16) -> String {
        let backend = ratatui::backend::TestBackend::new(width, height);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn every_window_is_drawn_in_every_theme_and_in_tiny_terminals() {
        let mut app = TuiApp::from_index(&core_store::VaultIndex::default());
        for i in 0..app.prefs.themes.len() {
            app.prefs.settings.theme = app.prefs.themes[i].name.clone();
            app.open_themes();
            assert!(screen(&app, 100, 30).contains(&format!("▶ {}", app.prefs.themes[i].name)));
        }
        let picker = Picker::default();
        for overlay in [
            None,
            Some(Overlay::Help(picker.clone())),
            Some(Overlay::Themes {
                picker,
                before: String::new(),
            }),
            Some(Overlay::Options { selected: 4 }),
        ] {
            app.overlay = overlay;
            for (w, h) in [(1, 1), (10, 4), (40, 12), (200, 60)] {
                screen(&app, w, h);
            }
        }
    }

    #[test]
    fn the_cheat_sheet_fits_all_keys_on_a_usual_screen_or_scrolls() {
        let mut app = TuiApp::from_index(&core_store::VaultIndex::default());
        let last = app.help_rows("").len() - 1;
        for selected in [0, last] {
            app.overlay = Some(Overlay::Help(Picker {
                query: String::new(),
                selected,
            }));
            let what = app.help_rows("")[selected].what;
            assert!(screen(&app, 80, 24).contains(what), "{what}");
        }
    }

    #[test]
    fn what_was_found_is_marked() {
        let p = TuiApp::from_index(&core_store::VaultIndex::default())
            .prefs
            .palette();
        let words = ["prod".to_owned(), "eu".to_owned()];
        let marked: Vec<String> = found("Prod-api-eu1", &words, Style::new(), p)
            .into_iter()
            .filter(|s| s.style.add_modifier.contains(Modifier::UNDERLINED))
            .map(|s| s.content.into_owned())
            .collect();
        assert_eq!(marked, ["Prod", "eu"]);
        assert_eq!(found("Köln", &["ö".to_owned()], Style::new(), p).len(), 3);
    }
}
