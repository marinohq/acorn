//! What a host takes from the groups it is in.

use std::collections::BTreeSet;

use core_domain::{Host, ItemId, ItemMeta, Username};

use crate::VaultIndex;

/// Deeper groups than this are a mistake. It also ends a circle.
const MAX_DEPTH: usize = 16;

impl VaultIndex {
    /// The host as it connects: what it doesn't say itself comes from its group, then from the
    /// group around that. The username is the one to log in with, so that of a credential counts.
    #[must_use]
    pub fn complete_host(&self, id: ItemId) -> Option<Host> {
        let mut host = self.host(id)?.1.clone();
        let mut group = host.group;
        host.username = self.username(host.credential).or(host.username);
        for _ in 0..MAX_DEPTH {
            let Some((_, g)) = group.and_then(|id| self.group(id)) else {
                break;
            };
            // An own credential that is gone stays: another must not go to this server instead.
            let taken = if host.credential.is_none() {
                g.credential
            } else {
                None
            };
            host.credential = host.credential.or(taken);
            host.username = host
                .username
                .or_else(|| self.username(taken))
                .or_else(|| g.username.clone());
            if host.jump_hosts.is_empty() && !self.leads_through(&g.jump_hosts, id) {
                host.jump_hosts.clone_from(&g.jump_hosts);
            }
            group = g.parent;
        }
        Some(host)
    }

    /// All hosts as they connect, in the order of [`VaultIndex::hosts`].
    #[must_use]
    pub fn complete_hosts(&self) -> Vec<(ItemMeta, Host)> {
        self.hosts()
            .filter_map(|(m, _)| Some((*m, self.complete_host(m.id)?)))
            .collect()
    }

    fn username(&self, credential: Option<ItemId>) -> Option<Username> {
        self.credential(credential?)?.1.username.clone()
    }

    /// Whether `host` is one of these jump hosts, or on the way to one.
    fn leads_through(&self, jumps: &[ItemId], host: ItemId) -> bool {
        let mut seen = BTreeSet::new();
        let mut next = jumps.to_vec();
        while let Some(id) = next.pop() {
            if id == host {
                return true;
            }
            if seen.insert(id)
                && let Some((_, h)) = self.host(id)
            {
                next.extend(&h.jump_hosts);
            }
        }
        false
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{
        Credential, CredentialSecret, Group, Hostname, ItemKind, ItemPayload, Label, VaultId,
    };

    use super::*;

    struct Lab {
        index: VaultIndex,
        vault: VaultId,
    }

    impl Lab {
        fn new() -> Self {
            Self {
                index: VaultIndex::default(),
                vault: VaultId::new(),
            }
        }

        fn add(&mut self, kind: ItemKind, item: ItemPayload) -> ItemId {
            let meta = ItemMeta::new(self.vault, kind);
            self.index.insert(meta, item);
            meta.id
        }

        fn credential(&mut self, username: Option<&str>) -> ItemId {
            let item = Credential {
                label: Label::new("key").unwrap(),
                username: username.map(name),
                secret: CredentialSecret::Agent,
                replaces: None,
                newer: core_domain::Newer::default(),
            };
            self.add(ItemKind::Credential, ItemPayload::Credential(item))
        }

        fn group(&mut self, change: impl FnOnce(&mut Group)) -> ItemId {
            let mut g = Group::new(Label::new("prod").unwrap());
            change(&mut g);
            self.add(ItemKind::Group, ItemPayload::Group(g))
        }

        fn host(&mut self, change: impl FnOnce(&mut Host)) -> ItemId {
            let mut h = Host::new(Label::new("web").unwrap(), Hostname::new("web").unwrap());
            change(&mut h);
            self.add(ItemKind::Host, ItemPayload::Host(h))
        }

        fn is(&self, id: ItemId) -> (Option<String>, Option<ItemId>, Vec<ItemId>) {
            let h = self.index.complete_host(id).unwrap();
            (
                h.username.map(|u| u.to_string()),
                h.credential,
                h.jump_hosts,
            )
        }
    }

    fn name(s: &str) -> Username {
        Username::new(s).unwrap()
    }

    #[test]
    fn a_host_takes_what_it_does_not_say_itself() {
        let mut lab = Lab::new();
        let (key, own_key) = (lab.credential(None), lab.credential(None));
        let (jump, own_jump) = (lab.host(|_| {}), lab.host(|_| {}));
        let group = lab.group(|g| {
            g.username = Some(name("deploy"));
            g.credential = Some(key);
            g.jump_hosts = vec![jump];
        });
        let plain = lab.host(|h| h.group = Some(group));
        assert_eq!(
            lab.is(plain),
            (Some("deploy".into()), Some(key), vec![jump])
        );
        let own = lab.host(|h| {
            h.group = Some(group);
            h.username = Some(name("ada"));
            h.credential = Some(own_key);
            h.jump_hosts = vec![own_jump];
        });
        assert_eq!(
            lab.is(own),
            (Some("ada".into()), Some(own_key), vec![own_jump])
        );
        let outside = lab.host(|_| {});
        assert_eq!(lab.is(outside), (None, None, vec![]));
    }

    #[test]
    fn the_nearest_group_counts_and_a_circle_of_groups_ends() {
        let mut lab = Lab::new();
        let key = lab.credential(None);
        let outer = lab.group(|g| {
            g.username = Some(name("root"));
            g.credential = Some(key);
        });
        let inner = lab.group(|g| {
            g.parent = Some(outer);
            g.username = Some(name("deploy"));
        });
        let host = lab.host(|h| h.group = Some(inner));
        assert_eq!(lab.is(host), (Some("deploy".into()), Some(key), vec![]));

        let (meta, mut g) = lab.index.group(outer).unwrap().clone();
        g.parent = Some(inner);
        g.credential = None;
        lab.index.insert(meta, ItemPayload::Group(g));
        assert_eq!(lab.is(host), (Some("deploy".into()), None, vec![]));
    }

    /// As it always was for a credential of the host. One of the group must not overrule the host.
    #[test]
    fn the_username_of_a_credential_counts_where_the_credential_is_set() {
        let mut lab = Lab::new();
        let key = lab.credential(Some("key-user"));
        let own = lab.host(|h| {
            h.username = Some(name("ada"));
            h.credential = Some(key);
        });
        assert_eq!(lab.is(own).0.unwrap(), "key-user");
        let group = lab.group(|g| {
            g.username = Some(name("deploy"));
            g.credential = Some(key);
        });
        let named = lab.host(|h| {
            h.group = Some(group);
            h.username = Some(name("ada"));
        });
        assert_eq!(lab.is(named), (Some("ada".into()), Some(key), vec![]));
        let plain = lab.host(|h| h.group = Some(group));
        assert_eq!(lab.is(plain).0.unwrap(), "key-user");
    }

    /// Otherwise a lost credential would send that of the group to a server it isn't meant for.
    #[test]
    fn a_credential_that_is_gone_is_not_replaced() {
        let mut lab = Lab::new();
        let (key, gone) = (lab.credential(None), ItemId::new());
        let group = lab.group(|g| g.credential = Some(key));
        let host = lab.host(|h| {
            h.group = Some(group);
            h.credential = Some(gone);
        });
        assert_eq!(lab.is(host).1, Some(gone));
    }

    #[test]
    fn the_way_into_a_group_does_not_lead_through_itself() {
        let mut lab = Lab::new();
        let group = lab.group(|_| {});
        let outer = lab.host(|h| h.group = Some(group));
        let inner = lab.host(|h| {
            h.group = Some(group);
            h.jump_hosts = vec![outer];
        });
        let web = lab.host(|h| h.group = Some(group));
        let (meta, mut g) = lab.index.group(group).unwrap().clone();
        g.jump_hosts = vec![inner];
        lab.index.insert(meta, ItemPayload::Group(g));
        assert_eq!(lab.is(web).2, vec![inner]);
        assert_eq!(lab.is(inner).2, vec![outer]);
        assert_eq!(lab.is(outer).2, vec![]);
    }
}
