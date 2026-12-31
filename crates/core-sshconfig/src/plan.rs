//! Turn a parsed config into vault changes: link `ProxyJump` hops to hosts, skip
//! hosts that are already there, and list the key files the hosts refer to.

use std::path::PathBuf;

use core_domain::{Host, Hostname, ItemId, Label, MAX_JUMP_HOSTS, Port, Username};

use crate::{DomainImport, JumpSpec, Warning, WarningKind};

/// A private key file referenced by `IdentityFile`, and the hosts that use it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFileUse {
    /// Expanded path of the key file. It may not exist.
    pub path: PathBuf,
    /// Hosts for which this is the first (preferred) key.
    pub hosts: Vec<ItemId>,
}

/// What an import would add to a vault.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportPlan {
    /// New hosts, including jump hosts that only appear in a `ProxyJump` line.
    pub hosts: Vec<(ItemId, Host)>,
    /// How many config entries were already in the vault.
    pub already_present: usize,
    /// Key files, for the caller to offer. Nothing has been read.
    pub key_files: Vec<KeyFileUse>,
    /// Hosts that were left out because a jump host could not be used.
    pub warnings: Vec<Warning>,
}

/// Plan an import against the hosts already in the vault.
///
/// A host whose `ProxyJump` cannot be represented is skipped with a warning: importing
/// it without its jump host would silently turn it into a direct connection.
#[must_use]
pub fn plan_import(imports: &[DomainImport], existing: &[(ItemId, Host)]) -> ImportPlan {
    let mut plan = ImportPlan::default();
    // Decide every alias's id first; ProxyJump may point forwards in the file.
    let entries: Vec<(ItemId, bool)> = imports
        .iter()
        .map(|i| match find_same(existing, &i.host) {
            Some(id) => (id, true),
            None => (ItemId::new(), false),
        })
        .collect();
    let aliases: Vec<(ItemId, &Host)> = entries
        .iter()
        .zip(imports)
        .map(|((id, _), i)| (*id, &i.host))
        .collect();
    let mut implied: Vec<(ItemId, Host)> = Vec::new();

    for (import, (id, present)) in imports.iter().zip(&entries) {
        if *present {
            plan.already_present += 1;
        } else {
            let mut host = import.host.clone();
            let jumps: Option<Vec<ItemId>> = import
                .proxy_jump
                .iter()
                .map(|spec| resolve_jump(spec, &aliases, existing, &mut implied))
                .collect();
            match jumps {
                Some(jumps) if jumps.len() <= MAX_JUMP_HOSTS && !jumps.contains(id) => {
                    host.jump_hosts = jumps;
                    plan.hosts.push((*id, host));
                }
                _ => {
                    plan.warnings.push(Warning {
                        file: import.source.0.clone(),
                        line: import.source.1,
                        kind: WarningKind::UnusableProxyJump {
                            alias: import.host.label.to_string(),
                        },
                    });
                    continue;
                }
            }
        }
        if let Some(path) = import.identity_files.first() {
            match plan.key_files.iter_mut().find(|k| &k.path == path) {
                Some(k) => k.hosts.push(*id),
                None => plan.key_files.push(KeyFileUse {
                    path: path.clone(),
                    hosts: vec![*id],
                }),
            }
        }
    }
    plan.hosts.extend(implied);
    plan
}

fn find_same(existing: &[(ItemId, Host)], host: &Host) -> Option<ItemId> {
    existing
        .iter()
        .find(|(_, h)| h.label == host.label && h.hostname == host.hostname && h.port == host.port)
        .map(|(id, _)| *id)
}

/// Find or create the host for one hop. `None` if it is not valid.
fn resolve_jump(
    spec: &JumpSpec,
    aliases: &[(ItemId, &Host)],
    existing: &[(ItemId, Host)],
    implied: &mut Vec<(ItemId, Host)>,
) -> Option<ItemId> {
    let user = spec.user.as_deref().map(Username::new).transpose().ok()?;
    let port = spec.port.map(Port::new).transpose().ok()?;
    let alias = aliases
        .iter()
        .find(|(_, h)| h.label.as_str() == spec.host)
        .copied();
    // `user@alias:port` overrides what the alias says, so it needs its own entry then.
    if let Some((id, host)) = alias
        && user
            .as_ref()
            .is_none_or(|u| host.username.as_ref() == Some(u))
        && port.is_none_or(|p| host.port == p)
    {
        return Some(id);
    }
    let mut host = match alias {
        Some((_, h)) => h.clone(),
        None => Host::new(
            Label::new(&spec.host).ok()?,
            Hostname::new(&spec.host).ok()?,
        ),
    };
    if let Some(user) = user {
        host.username = Some(user);
    }
    if let Some(port) = port {
        host.port = port;
    }
    let mut label = spec.host.clone();
    if let Some(user) = &spec.user {
        label = format!("{user}@{label}");
    }
    if let Some(port) = spec.port {
        label = format!("{label}:{port}");
    }
    host.label = Label::new(label).ok()?;
    if let Some(id) = find_same(existing, &host).or_else(|| find_same(implied, &host)) {
        return Some(id);
    }
    let id = ItemId::new();
    implied.push((id, host));
    Some(id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{ParseOptions, parse_str};

    fn imports(text: &str) -> Vec<DomainImport> {
        let opts = ParseOptions {
            home_dir: Some("/home/ada".into()),
            ..ParseOptions::default()
        };
        parse_str(text, &opts).resolve_all().to_domain().0
    }

    fn by_label<'a>(plan: &'a ImportPlan, label: &str) -> &'a (ItemId, Host) {
        plan.hosts
            .iter()
            .find(|(_, h)| h.label.as_str() == label)
            .unwrap()
    }

    #[test]
    fn proxy_jump_links_to_an_alias_even_when_it_comes_later() {
        let plan = plan_import(
            &imports(
                "Host db\n  HostName 10.0.0.5\n  ProxyJump edge\nHost edge\n  HostName edge.example\n",
            ),
            &[],
        );
        assert_eq!(plan.hosts.len(), 2);
        assert_eq!(
            by_label(&plan, "db").1.jump_hosts,
            [by_label(&plan, "edge").0]
        );
    }

    #[test]
    fn unnamed_jump_hosts_are_created_once_and_keep_their_order() {
        let plan = plan_import(
            &imports(
                "Host a\n  ProxyJump ops@one.example:2222,two.example\nHost b\n  ProxyJump two.example\n",
            ),
            &[],
        );
        assert_eq!(plan.hosts.len(), 4);
        let one = by_label(&plan, "ops@one.example:2222");
        let two = by_label(&plan, "two.example");
        assert_eq!(one.1.hostname.as_str(), "one.example");
        assert_eq!(one.1.port.get(), 2222);
        assert_eq!(one.1.username.as_ref().unwrap().as_str(), "ops");
        assert_eq!(by_label(&plan, "a").1.jump_hosts, [one.0, two.0]);
        assert_eq!(by_label(&plan, "b").1.jump_hosts, [two.0]);
    }

    #[test]
    fn an_alias_with_an_override_keeps_its_real_hostname() {
        let plan = plan_import(
            &imports(
                "Host edge\n  HostName edge.example\n  User ada\nHost db\n  ProxyJump root@edge\n",
            ),
            &[],
        );
        let hop = by_label(&plan, "root@edge");
        assert_eq!(hop.1.hostname.as_str(), "edge.example");
        assert_eq!(by_label(&plan, "db").1.jump_hosts, [hop.0]);
    }

    #[test]
    fn importing_twice_adds_nothing() {
        let config = imports("Host db\n  ProxyJump ops@one.example\n  IdentityFile ~/.ssh/id_db\n");
        let first = plan_import(&config, &[]);
        let again = plan_import(&config, &first.hosts);
        assert!(again.hosts.is_empty());
        assert_eq!(again.already_present, 1);
        // Keys can still be offered for hosts that are already there.
        assert_eq!(again.key_files, first.key_files);
    }

    #[test]
    fn a_host_is_not_imported_without_its_jump_host() {
        let plan = plan_import(&imports("Host loop\n  ProxyJump loop\nHost ok\n"), &[]);
        assert_eq!(plan.hosts.len(), 1);
        assert_eq!(plan.hosts[0].1.label.as_str(), "ok");
        assert_eq!(
            plan.warnings[0].to_string(),
            "<memory>:1: loop was not imported: its ProxyJump can't be used"
        );
    }

    #[test]
    fn key_files_list_every_host_that_uses_them() {
        let plan = plan_import(
            &imports(
                "Host a\n  IdentityFile ~/.ssh/id_ed25519\nHost b\n  IdentityFile ~/.ssh/id_ed25519\nHost c\n",
            ),
            &[],
        );
        assert_eq!(plan.key_files.len(), 1);
        assert_eq!(
            plan.key_files[0].path,
            PathBuf::from("/home/ada/.ssh/id_ed25519")
        );
        assert_eq!(
            plan.key_files[0].hosts,
            [by_label(&plan, "a").0, by_label(&plan, "b").0]
        );
    }
}
