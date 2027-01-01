//! Pure Ratatui application state machine (decoupled from terminal I/O for full unit testing).

use core_domain::{Environment, HealthReport, Host, ItemId, ItemMeta, Snippet, Tunnel};
use core_store::VaultIndex;
use core_term::detect_terminals;

use crate::overlay::Overlay;
use crate::prefs::Prefs;

/// Active view tab inside the TUI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveTab {
    Hosts,
    Snippets,
    Tunnels,
    Health,
}

impl ActiveTab {
    pub const ALL: [Self; 4] = [Self::Hosts, Self::Snippets, Self::Tunnels, Self::Health];

    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Hosts => "Hosts",
            Self::Snippets => "Snippets",
            Self::Tunnels => "Tunnels",
            Self::Health => "Health",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Hosts => Self::Snippets,
            Self::Snippets => Self::Tunnels,
            Self::Tunnels => Self::Health,
            Self::Health => Self::Hosts,
        }
    }

    #[must_use]
    pub const fn prev(self) -> Self {
        match self {
            Self::Hosts => Self::Health,
            Self::Snippets => Self::Hosts,
            Self::Tunnels => Self::Snippets,
            Self::Health => Self::Tunnels,
        }
    }
}

/// High-level action requested by the user in the TUI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TuiAction {
    Quit,
    Lock,
    ConnectHost(ItemId),
    LaunchExternal(ItemId),
}

/// Whether every word is somewhere in the fields, in any order. The words are lowercase.
pub fn has_all(words: &[String], fields: &[&str]) -> bool {
    let fields: Vec<String> = fields.iter().map(|f| f.to_lowercase()).collect();
    words.iter().all(|w| fields.iter().any(|f| f.contains(w)))
}

/// Pure UI state for the Ratatui host/snippet/tunnel/health browser.
pub struct TuiApp {
    pub tab: ActiveTab,
    pub search_query: String,
    pub searching: bool,
    pub selected: usize,
    pub status_message: String,
    pub detected_terminals: Vec<String>,
    pub hosts: Vec<(ItemMeta, Host)>,
    pub snippets: Vec<(ItemMeta, Snippet)>,
    pub tunnels: Vec<(ItemMeta, Tunnel)>,
    pub health: HealthReport,
    pub prefs: Prefs,
    pub overlay: Option<Overlay>,
}

impl TuiApp {
    /// Build TUI state from a decrypted in-memory [`VaultIndex`].
    #[must_use]
    pub fn from_index(index: &VaultIndex) -> Self {
        let mut hosts: Vec<(ItemMeta, Host)> = index.hosts().cloned().collect();
        hosts.sort_by(|a, b| a.1.label.as_str().cmp(b.1.label.as_str()));
        let mut snippets: Vec<(ItemMeta, Snippet)> = index.snippets().cloned().collect();
        snippets.sort_by(|a, b| a.1.label.as_str().cmp(b.1.label.as_str()));
        let mut tunnels: Vec<(ItemMeta, Tunnel)> = index.tunnels().cloned().collect();
        tunnels.sort_by(|a, b| a.1.label.as_str().cmp(b.1.label.as_str()));
        let health = index.health_report();
        let detected_terminals = detect_terminals()
            .into_iter()
            .filter(|t| t.available)
            .map(|t| t.label.to_owned())
            .collect();

        Self {
            tab: ActiveTab::Hosts,
            search_query: String::new(),
            searching: false,
            selected: 0,
            status_message: String::new(),
            detected_terminals,
            hosts,
            snippets,
            tunnels,
            health,
            prefs: Prefs::default(),
            overlay: None,
        }
    }

    /// Hosts matching the current search query.
    #[must_use]
    pub fn filtered_hosts(&self) -> Vec<&(ItemMeta, Host)> {
        let words = self.search_words();
        self.hosts
            .iter()
            .filter(|(_, h)| {
                let mut fields = vec![h.label.as_str()];
                fields.extend(h.addresses().map(|a| a.as_str()));
                fields.extend(h.username.as_ref().map(|u| u.as_str()));
                fields.extend(h.environment.name());
                fields.extend(h.tags.iter().map(|t| t.as_str()));
                has_all(&words, &fields)
            })
            .collect()
    }

    /// Snippets matching the current search query.
    #[must_use]
    pub fn filtered_snippets(&self) -> Vec<&(ItemMeta, Snippet)> {
        let words = self.search_words();
        self.snippets
            .iter()
            .filter(|(_, s)| has_all(&words, &[s.label.as_str(), &s.command]))
            .collect()
    }

    /// Tunnels matching the current search query.
    #[must_use]
    pub fn filtered_tunnels(&self) -> Vec<&(ItemMeta, Tunnel)> {
        let words = self.search_words();
        self.tunnels
            .iter()
            .filter(|(_, t)| has_all(&words, &[t.label.as_str(), &t.kind.summary()]))
            .collect()
    }

    #[must_use]
    pub fn search_words(&self) -> Vec<String> {
        self.search_query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect()
    }

    /// Change the search. What was selected may be gone, so begin at the top.
    pub fn set_search(&mut self, query: String) {
        self.search_query = query;
        self.selected = 0;
    }

    /// Length of the currently active list.
    #[must_use]
    pub fn current_len(&self) -> usize {
        match self.tab {
            ActiveTab::Hosts => self.filtered_hosts().len(),
            ActiveTab::Snippets => self.filtered_snippets().len(),
            ActiveTab::Tunnels => self.filtered_tunnels().len(),
            ActiveTab::Health => self.health.findings.len(),
        }
    }

    pub fn move_down(&mut self) {
        let len = self.current_len();
        if len > 0 {
            self.selected = (self.selected + 1) % len;
        }
    }

    pub fn move_up(&mut self) {
        let len = self.current_len();
        if len > 0 {
            self.selected = if self.selected == 0 {
                len - 1
            } else {
                self.selected - 1
            };
        }
    }

    /// Move by many rows and stop at the ends: a page, or `isize::MAX` for the last row.
    pub fn move_by(&mut self, rows: isize) {
        let last = self.current_len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(rows).min(last);
    }

    pub fn next_tab(&mut self) {
        self.show_tab(self.tab.next());
    }

    pub fn prev_tab(&mut self) {
        self.show_tab(self.tab.prev());
    }

    pub fn show_tab(&mut self, tab: ActiveTab) {
        self.tab = tab;
        self.selected = 0;
    }

    /// Selected host ID when on the Hosts tab.
    #[must_use]
    pub fn selected_host_id(&self) -> Option<ItemId> {
        if self.tab != ActiveTab::Hosts {
            return None;
        }
        let hosts = self.filtered_hosts();
        hosts.get(self.selected).map(|(m, _)| m.id)
    }

    /// Format environment badge text for a host.
    #[must_use]
    pub fn env_badge(env: &Environment) -> String {
        match env {
            Environment::Staging => "[STG]".to_owned(),
            other => other
                .name()
                .map(|n| format!("[{}]", n.to_uppercase()))
                .unwrap_or_default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use core_domain::{Hostname, ItemKind, ItemPayload, Label, VaultId};

    use super::*;

    #[test]
    fn tui_filtering_navigation_and_selection_work() {
        let vid = VaultId::new();
        let mut h1 = Host::new(
            Label::new("prod-api").unwrap(),
            Hostname::new("api.prod.example").unwrap(),
        );
        h1.environment = Environment::Prod;
        let m1 = ItemMeta::new(vid, ItemKind::Host);

        let h2 = Host::new(
            Label::new("dev-box").unwrap(),
            Hostname::new("dev.internal").unwrap(),
        );
        let m2 = ItemMeta::new(vid, ItemKind::Host);

        let idx = VaultIndex::from_items(vec![
            (m1, ItemPayload::Host(h1)),
            (m2, ItemPayload::Host(h2)),
        ]);

        let mut app = TuiApp::from_index(&idx);
        assert_eq!(app.filtered_hosts().len(), 2);
        // Sorted alphabetically: dev-box (0), prod-api (1)
        assert_eq!(app.selected_host_id(), Some(m2.id));
        app.move_down();
        assert_eq!(app.selected_host_id(), Some(m1.id));

        app.search_query = "prod".into();
        app.selected = 0;
        assert_eq!(app.filtered_hosts().len(), 1);
        assert_eq!(app.selected_host_id(), Some(m1.id));

        app.next_tab();
        assert_eq!(app.tab, ActiveTab::Snippets);
        assert_eq!(app.selected_host_id(), None);
    }

    #[test]
    fn a_search_takes_words_in_any_order_from_any_field() {
        let host = |label: &str, name: &str, env: Environment| {
            let mut h = Host::new(Label::new(label).unwrap(), Hostname::new(name).unwrap());
            h.environment = env;
            (
                ItemMeta::new(VaultId::new(), ItemKind::Host),
                ItemPayload::Host(h),
            )
        };
        let mut app = TuiApp::from_index(&VaultIndex::from_items(vec![
            host("Datenbank Köln", "db1.example", Environment::Prod),
            host("Datenbank Bonn", "db2.example", Environment::Dev),
        ]));
        let mut found = |query: &str| {
            app.set_search(query.into());
            app.filtered_hosts().len()
        };
        assert_eq!(found("example datenbank"), 2);
        assert_eq!(found("prod db"), 1);
        assert_eq!(found("KÖLN"), 1);
        assert_eq!(found("prod db2"), 0);
        assert_eq!(found("  "), 2);
    }

    #[test]
    fn a_page_stops_at_the_ends() {
        let items = (0..30).map(|i| {
            let h = Host::new(
                Label::new(format!("h{i:02}")).unwrap(),
                Hostname::new("h.example").unwrap(),
            );
            (
                ItemMeta::new(VaultId::new(), ItemKind::Host),
                ItemPayload::Host(h),
            )
        });
        let mut app = TuiApp::from_index(&VaultIndex::from_items(items.collect()));
        app.move_by(10);
        app.move_by(10);
        assert_eq!(app.selected, 20);
        app.move_by(isize::MAX);
        assert_eq!(app.selected, 29);
        app.move_by(-10);
        assert_eq!(app.selected, 19);
        app.move_by(isize::MIN);
        assert_eq!(app.selected, 0);
        app.set_search("nothing".into());
        app.move_by(10);
        assert_eq!((app.selected, app.selected_host_id()), (0, None));
    }
}
