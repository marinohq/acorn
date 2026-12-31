//! OpenSSH client configuration (`ssh_config(5)`) exporter.
//!
//! Exports vault hosts and associated port-forwarding tunnels to standard OpenSSH
//! config syntax. Secrets (passwords, private keys, passphrases) are never exported.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use core_domain::{Host, ItemId, ItemMeta, ProxyKind, Tunnel, TunnelKind};

/// Render vault hosts and optional tunnels as a standard OpenSSH `ssh_config(5)` file.
///
/// Hosts are emitted in deterministic label order. ProxyJump references are resolved
/// to their sanitized alias when the jump host is present in `hosts`.
#[must_use]
pub fn export_ssh_config(hosts: &[(ItemMeta, Host)], tunnels: &[(ItemMeta, Tunnel)]) -> String {
    let mut out = String::new();
    out.push_str("# Exported OpenSSH configuration\n");
    out.push_str("# Credentials and private keys remain encrypted in your vault.\n\n");

    let mut alias_by_id: BTreeMap<ItemId, String> = BTreeMap::new();
    let mut sorted: Vec<&(ItemMeta, Host)> = hosts.iter().collect();
    sorted.sort_by(|a, b| a.1.label.as_str().cmp(b.1.label.as_str()));

    let mut used_aliases: BTreeMap<String, usize> = BTreeMap::new();
    for (meta, host) in &sorted {
        let base = sanitize_alias(host.label.as_str());
        let count = used_aliases.entry(base.clone()).or_insert(0);
        *count += 1;
        let alias = if *count == 1 {
            base
        } else {
            format!("{base}-{count}")
        };
        alias_by_id.insert(meta.id, alias);
    }

    let mut tunnels_by_host: BTreeMap<ItemId, Vec<&Tunnel>> = BTreeMap::new();
    for (_, t) in tunnels {
        tunnels_by_host.entry(t.host_id).or_default().push(t);
    }

    for (meta, host) in sorted {
        let alias = alias_by_id
            .get(&meta.id)
            .cloned()
            .unwrap_or_else(|| sanitize_alias(host.label.as_str()));
        let _ = writeln!(out, "Host {alias}");
        let _ = writeln!(out, "    HostName {}", host.hostname.as_str());
        if let Some(user) = &host.username {
            let _ = writeln!(out, "    User {}", user.as_str());
        }
        if host.port.get() != 22 {
            let _ = writeln!(out, "    Port {}", host.port.get());
        }
        if !host.jump_hosts.is_empty() {
            let hops: Vec<String> = host
                .jump_hosts
                .iter()
                .filter_map(|id| alias_by_id.get(id).cloned())
                .collect();
            if !hops.is_empty() {
                let _ = writeln!(out, "    ProxyJump {}", hops.join(","));
            }
        }
        // One line: OpenSSH reads only the first SetEnv. It has no way to write these signs here.
        let env: Vec<String> = host
            .env
            .iter()
            .filter(|(_, value)| !value.contains(['"', '\\', '%', '$']))
            .map(|(name, value)| format!("{name}=\"{value}\""))
            .collect();
        if !env.is_empty() {
            let _ = writeln!(out, "    SetEnv {}", env.join(" "));
        }
        // OpenSSH takes either this or ProxyJump. A jump host brings its own proxy.
        if let Some(proxy) = host.proxy.as_ref().filter(|_| host.jump_hosts.is_empty()) {
            let kind = match proxy.kind {
                ProxyKind::Socks5 => "5",
                ProxyKind::Http => "connect",
            };
            let _ = writeln!(
                out,
                "    ProxyCommand nc -X {kind} -x {}:{} %h %p",
                proxy.host.as_str(),
                proxy.port.get()
            );
        }
        if let Some(host_tunnels) = tunnels_by_host.get(&meta.id) {
            for t in host_tunnels {
                match &t.kind {
                    TunnelKind::Local {
                        bind_host,
                        bind_port,
                        target_host,
                        target_port,
                    } => {
                        let _ = writeln!(
                            out,
                            "    LocalForward {}:{} {}:{}",
                            bind_host.as_str(),
                            bind_port.get(),
                            target_host.as_str(),
                            target_port.get()
                        );
                    }
                    TunnelKind::Remote {
                        bind_host,
                        bind_port,
                        target_host,
                        target_port,
                    } => {
                        let _ = writeln!(
                            out,
                            "    RemoteForward {}:{} {}:{}",
                            bind_host.as_str(),
                            bind_port.get(),
                            target_host.as_str(),
                            target_port.get()
                        );
                    }
                    TunnelKind::Dynamic {
                        bind_host,
                        bind_port,
                    } => {
                        let _ = writeln!(
                            out,
                            "    DynamicForward {}:{}",
                            bind_host.as_str(),
                            bind_port.get()
                        );
                    }
                }
            }
        }
        out.push('\n');
    }

    out
}

fn sanitize_alias(label: &str) -> String {
    let mut s = String::with_capacity(label.len());
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            s.push(ch);
        } else if ch.is_whitespace() {
            s.push('-');
        }
    }
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() {
        "host".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use core_domain::{Hostname, ItemKind, Label, Port, Username, VaultId};

    use super::*;
    use crate::{ParseOptions, parse_str};

    #[test]
    fn export_round_trips_through_parser() {
        let vid = VaultId::new();
        let bastion_meta = ItemMeta::new(vid, ItemKind::Host);
        let mut bastion = Host::new(
            Label::new("bastion").unwrap(),
            Hostname::new("bastion.example.com").unwrap(),
        );
        bastion.username = Some(Username::new("ops").unwrap());

        let app_meta = ItemMeta::new(vid, ItemKind::Host);
        let mut app = Host::new(
            Label::new("prod app").unwrap(),
            Hostname::new("10.0.2.5").unwrap(),
        );
        app.username = Some(Username::new("deploy").unwrap());
        app.port = Port::new(2222).unwrap();
        app.jump_hosts.push(bastion_meta.id);
        app.proxy = Some("http://unused:1".parse().unwrap());
        bastion.proxy = Some("socks5://proxy:9050".parse().unwrap());
        for (k, v) in [("LC_A", "one two"), ("LC_B", "x"), ("LC_C", "a\"b")] {
            bastion.env.insert(k.into(), v.into());
        }

        let tunnel_meta = ItemMeta::new(vid, ItemKind::Tunnel);
        let tunnel = Tunnel::new(
            Label::new("db").unwrap(),
            app_meta.id,
            TunnelKind::Local {
                bind_host: Hostname::new("127.0.0.1").unwrap(),
                bind_port: Port::new(5432).unwrap(),
                target_host: Hostname::new("127.0.0.1").unwrap(),
                target_port: Port::new(5432).unwrap(),
            },
        );

        let exported = export_ssh_config(
            &[(bastion_meta, bastion), (app_meta, app)],
            &[(tunnel_meta, tunnel)],
        );
        assert!(exported.contains("ProxyJump bastion"));
        assert!(exported.contains("    ProxyCommand nc -X 5 -x proxy:9050 %h %p\n"));
        assert_eq!(exported.matches("ProxyCommand").count(), 1);
        assert!(exported.contains("    SetEnv LC_A=\"one two\" LC_B=\"x\"\n"));
        assert!(exported.contains("LocalForward 127.0.0.1:5432 127.0.0.1:5432"));

        let parsed = parse_str(&exported, &ParseOptions::default()).resolve_all();
        assert_eq!(parsed.hosts.len(), 2);
        let prod = parsed
            .hosts
            .iter()
            .find(|h| h.alias == "prod-app")
            .expect("prod-app parsed back");
        assert_eq!(prod.hostname, "10.0.2.5");
        assert_eq!(prod.user.as_deref(), Some("deploy"));
        assert_eq!(prod.port, 2222);
        assert_eq!(prod.proxy_jump.len(), 1);
        assert_eq!(prod.proxy_jump[0].host, "bastion");
    }
}
