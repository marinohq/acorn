use std::collections::BTreeMap;

use core_domain::{
    Credential, Group, HealthReport, Host, ItemId, ItemMeta, ItemPayload, KnownHost, Snippet,
    Tunnel, audit_vault_health,
};

/// Decrypted in-memory index of a single unlocked vault.
///
/// Built from [`crate::VaultStore::list_items`] on unlock and dropped on lock.
#[derive(Default)]
pub struct VaultIndex {
    hosts: BTreeMap<ItemId, (ItemMeta, Host)>,
    credentials: BTreeMap<ItemId, (ItemMeta, Credential)>,
    groups: BTreeMap<ItemId, (ItemMeta, Group)>,
    known_hosts: BTreeMap<ItemId, (ItemMeta, KnownHost)>,
    snippets: BTreeMap<ItemId, (ItemMeta, Snippet)>,
    tunnels: BTreeMap<ItemId, (ItemMeta, Tunnel)>,
}

impl VaultIndex {
    /// Build an index from decrypted `(ItemMeta, ItemPayload)` pairs.
    #[must_use]
    pub fn from_items(items: Vec<(ItemMeta, ItemPayload)>) -> Self {
        let mut idx = Self::default();
        for (meta, payload) in items {
            if !meta.deleted {
                idx.insert(meta, payload);
            }
        }
        idx
    }

    /// Insert or replace a decrypted item in the index.
    pub fn insert(&mut self, meta: ItemMeta, payload: ItemPayload) {
        let id = meta.id;
        match payload {
            ItemPayload::Host(h) => {
                self.hosts.insert(id, (meta, h));
            }
            ItemPayload::Credential(c) => {
                self.credentials.insert(id, (meta, c));
            }
            ItemPayload::Group(g) => {
                self.groups.insert(id, (meta, g));
            }
            ItemPayload::KnownHost(k) => {
                self.known_hosts.insert(id, (meta, k));
            }
            ItemPayload::Snippet(s) => {
                self.snippets.insert(id, (meta, s));
            }
            ItemPayload::Tunnel(t) => {
                self.tunnels.insert(id, (meta, t));
            }
        }
    }

    /// Remove an item from whichever collection holds it.
    pub fn remove(&mut self, id: ItemId) {
        self.hosts.remove(&id);
        self.credentials.remove(&id);
        self.groups.remove(&id);
        self.known_hosts.remove(&id);
        self.snippets.remove(&id);
        self.tunnels.remove(&id);
    }

    /// Get a host by ID.
    #[must_use]
    pub fn host(&self, id: ItemId) -> Option<&(ItemMeta, Host)> {
        self.hosts.get(&id)
    }

    /// Get a credential by ID.
    #[must_use]
    pub fn credential(&self, id: ItemId) -> Option<&(ItemMeta, Credential)> {
        self.credentials.get(&id)
    }

    /// Get a group by ID.
    #[must_use]
    pub fn group(&self, id: ItemId) -> Option<&(ItemMeta, Group)> {
        self.groups.get(&id)
    }

    /// All hosts in deterministic ID order.
    pub fn hosts(&self) -> impl Iterator<Item = &(ItemMeta, Host)> {
        self.hosts.values()
    }

    /// All credentials in deterministic ID order.
    pub fn credentials(&self) -> impl Iterator<Item = &(ItemMeta, Credential)> {
        self.credentials.values()
    }

    /// All groups in deterministic ID order.
    pub fn groups(&self) -> impl Iterator<Item = &(ItemMeta, Group)> {
        self.groups.values()
    }

    /// All known hosts in deterministic ID order.
    pub fn known_hosts(&self) -> impl Iterator<Item = &(ItemMeta, KnownHost)> {
        self.known_hosts.values()
    }

    /// Get a snippet by ID.
    #[must_use]
    pub fn snippet(&self, id: ItemId) -> Option<&(ItemMeta, Snippet)> {
        self.snippets.get(&id)
    }

    /// All snippets in deterministic ID order.
    pub fn snippets(&self) -> impl Iterator<Item = &(ItemMeta, Snippet)> {
        self.snippets.values()
    }

    /// Get a tunnel by ID.
    #[must_use]
    pub fn tunnel(&self, id: ItemId) -> Option<&(ItemMeta, Tunnel)> {
        self.tunnels.get(&id)
    }

    /// All tunnels in deterministic ID order.
    pub fn tunnels(&self) -> impl Iterator<Item = &(ItemMeta, Tunnel)> {
        self.tunnels.values()
    }

    /// Run a Watchtower-style security health audit on the unlocked vault.
    #[must_use]
    pub fn health_report(&self) -> HealthReport {
        audit_vault_health(&self.complete_hosts(), self.credentials.values())
    }

    /// Case-insensitive substring search across host label, hostname, username, tags, and notes.
    #[must_use]
    pub fn search_hosts(&self, query: &str) -> Vec<&(ItemMeta, Host)> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.hosts.values().collect();
        }
        self.hosts
            .values()
            .filter(|(_, h)| {
                h.label.as_str().to_ascii_lowercase().contains(&q)
                    || h.addresses()
                        .any(|a| a.as_str().to_ascii_lowercase().contains(&q))
                    || h.username
                        .as_ref()
                        .is_some_and(|u| u.as_str().to_ascii_lowercase().contains(&q))
                    || h.tags.iter().any(|t| t.as_str().contains(&q))
                    || h.notes
                        .as_ref()
                        .is_some_and(|n| n.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }
}
