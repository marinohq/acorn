use std::collections::{BTreeMap, BTreeSet};

use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};

use crate::{Credential, CredentialSecret, Host, ItemId, ItemMeta};

/// Severity of a vault security health finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthSeverity {
    Info,
    Warning,
    Critical,
}

/// Category of a vault security health finding. Never contains secret material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HealthFindingKind {
    WeakPassword,
    UnencryptedPrivateKey,
    Osc52EnabledOnProd,
    MultilinePasteGuardDisabledOnProd,
    OrphanedCredentialReference,
    OrphanedJumpHostReference,
    JumpHostCycle,
    /// This host could sign in with a key.
    SignsInWithPassword,
    /// A key took its place, and no host uses it any more.
    PasswordNoLongerUsed,
}

/// A single actionable security health finding (secret-free).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthFinding {
    pub item_id: ItemId,
    pub item_label: String,
    pub severity: HealthSeverity,
    pub kind: HealthFindingKind,
    pub message: String,
    pub remediation: String,
}

/// Watchtower-style security posture summary for an unlocked vault.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReport {
    /// Overall security score from `0` to `100`.
    pub score: u8,
    pub total_hosts: usize,
    pub total_credentials: usize,
    pub findings: Vec<HealthFinding>,
}

/// Audit a vault's hosts and credentials for common security hygiene issues.
///
/// Pure function: performs no I/O and never copies secret bytes into the returned report.
#[must_use]
pub fn audit_vault_health<'a>(
    hosts: impl IntoIterator<Item = &'a (ItemMeta, Host)>,
    credentials: impl IntoIterator<Item = &'a (ItemMeta, Credential)>,
) -> HealthReport {
    let host_map: BTreeMap<ItemId, &Host> = hosts.into_iter().map(|(m, h)| (m.id, h)).collect();
    let cred_map: BTreeMap<ItemId, &Credential> =
        credentials.into_iter().map(|(m, c)| (m.id, c)).collect();

    let mut findings = Vec::new();
    let used: BTreeSet<ItemId> = host_map.values().filter_map(|h| h.credential).collect();
    let replaced: BTreeSet<ItemId> = cred_map.values().filter_map(|c| c.replaces).collect();

    for (&id, cred) in &cred_map {
        match &cred.secret {
            CredentialSecret::Password { password } => {
                if replaced.contains(&id) && !used.contains(&id) {
                    findings.push(HealthFinding {
                        item_id: id,
                        item_label: cred.label.as_str().to_owned(),
                        severity: HealthSeverity::Info,
                        kind: HealthFindingKind::PasswordNoLongerUsed,
                        message: "No server here signs in with this password any more.".into(),
                        remediation: "Keep it if you need it for sudo, or delete it in Keychain."
                            .into(),
                    });
                }
                let pw = password.expose_secret();
                if is_weak_password(pw) {
                    findings.push(HealthFinding {
                        item_id: id,
                        item_label: cred.label.as_str().to_owned(),
                        severity: HealthSeverity::Critical,
                        kind: HealthFindingKind::WeakPassword,
                        message: "This password is short or simple, so it can be guessed.".into(),
                        remediation:
                            "Use a key instead, or a random password of 16 characters or more."
                                .into(),
                    });
                }
            }
            CredentialSecret::PrivateKey {
                private_key,
                passphrase,
                ..
            } => {
                let pem = private_key.expose_secret();
                // Acorn made this one for the vault, which is what protects it.
                if cred.replaces.is_none() && passphrase.is_none() && !pem.contains("ENCRYPTED") {
                    findings.push(HealthFinding {
                        item_id: id,
                        item_label: cred.label.as_str().to_owned(),
                        severity: HealthSeverity::Info,
                        kind: HealthFindingKind::UnencryptedPrivateKey,
                        message: "This key has no passphrase of its own. Your vault protects it here."
                            .into(),
                        remediation:
                            "If a copy is in ~/.ssh too, anybody who gets that file can use it. Give it a passphrase with ssh-keygen -p."
                                .into(),
                    });
                }
            }
            CredentialSecret::Agent => {}
        }
    }

    for (&id, host) in &host_map {
        if let Some(cred) = host.credential.and_then(|c| cred_map.get(&c))
            && matches!(cred.secret, CredentialSecret::Password { .. })
        {
            findings.push(HealthFinding {
                item_id: id,
                item_label: host.label.as_str().to_owned(),
                severity: HealthSeverity::Info,
                kind: HealthFindingKind::SignsInWithPassword,
                message: "Signs in with a saved password.".into(),
                remediation: "A key can't be guessed, and the server never sees its secret half."
                    .into(),
            });
        }
        if host.environment.is_protected() && host.osc52_clipboard {
            findings.push(HealthFinding {
                item_id: id,
                item_label: host.label.as_str().to_owned(),
                severity: HealthSeverity::Warning,
                kind: HealthFindingKind::Osc52EnabledOnProd,
                message: "Programs on this production server can change your clipboard.".into(),
                remediation: "Turn it off in the host's settings, unless you need it.".into(),
            });
        }
        if host.environment.is_protected() && !host.should_confirm_multiline_paste() {
            findings.push(HealthFinding {
                item_id: id,
                item_label: host.label.as_str().to_owned(),
                severity: HealthSeverity::Warning,
                kind: HealthFindingKind::MultilinePasteGuardDisabledOnProd,
                message: "Acorn doesn't ask before it pastes several lines on this production server.".into(),
                remediation:
                    "Each pasted line runs at once. Turn the question on again in the host's settings."
                        .into(),
            });
        }
        if let Some(cred_id) = host.credential
            && !cred_map.contains_key(&cred_id)
        {
            findings.push(HealthFinding {
                item_id: id,
                item_label: host.label.as_str().to_owned(),
                severity: HealthSeverity::Warning,
                kind: HealthFindingKind::OrphanedCredentialReference,
                message: "The credential of this host was deleted.".into(),
                remediation:
                    "Choose another credential, or your SSH agent, in the host's settings.".into(),
            });
        }
        for &jump_id in &host.jump_hosts {
            if !host_map.contains_key(&jump_id) {
                findings.push(HealthFinding {
                    item_id: id,
                    item_label: host.label.as_str().to_owned(),
                    severity: HealthSeverity::Warning,
                    kind: HealthFindingKind::OrphanedJumpHostReference,
                    message: "A jump host on the way to this server was deleted.".into(),
                    remediation: "Choose another jump host, or none, in the host's settings."
                        .into(),
                });
            }
        }
        if has_jump_cycle(id, &host_map) {
            findings.push(HealthFinding {
                item_id: id,
                item_label: host.label.as_str().to_owned(),
                severity: HealthSeverity::Critical,
                kind: HealthFindingKind::JumpHostCycle,
                message: "The jump hosts of this server lead back to it, so Acorn can't connect."
                    .into(),
                remediation: "Take one of them out of the chain in the host's settings.".into(),
            });
        }
    }

    findings.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.item_label.cmp(&b.item_label))
    });

    let penalty: u32 = findings
        .iter()
        .map(|f| match f.severity {
            HealthSeverity::Critical => 20,
            HealthSeverity::Warning => 8,
            HealthSeverity::Info => 2,
        })
        .sum();
    let score = 100u32.saturating_sub(penalty) as u8;

    HealthReport {
        score,
        total_hosts: host_map.len(),
        total_credentials: cred_map.len(),
        findings,
    }
}

fn is_weak_password(pw: &str) -> bool {
    if pw.len() < 12 {
        return true;
    }
    let has_lower = pw.bytes().any(|b| b.is_ascii_lowercase());
    let has_upper = pw.bytes().any(|b| b.is_ascii_uppercase());
    let has_digit = pw.bytes().any(|b| b.is_ascii_digit());
    let has_symbol = pw
        .bytes()
        .any(|b| !b.is_ascii_alphanumeric() && !b.is_ascii_whitespace());
    let classes =
        u8::from(has_lower) + u8::from(has_upper) + u8::from(has_digit) + u8::from(has_symbol);
    classes < 2
}

fn has_jump_cycle(start: ItemId, hosts: &BTreeMap<ItemId, &Host>) -> bool {
    let mut visited = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(curr) = stack.pop() {
        if let Some(h) = hosts.get(&curr) {
            for &next in &h.jump_hosts {
                if next == start {
                    return true;
                }
                if visited.insert(next) {
                    stack.push(next);
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Environment;
    use crate::{Hostname, ItemKind, Label, VaultId};
    use secrecy::SecretString;

    #[test]
    fn flags_weak_password_and_prod_risks_without_leaking_secrets() {
        let vid = VaultId::new();
        let mut prod = Host::new(
            Label::new("prod-api").unwrap(),
            Hostname::new("10.0.0.10").unwrap(),
        );
        prod.environment = Environment::Prod;
        prod.osc52_clipboard = true;
        prod.confirm_multiline_paste = Some(false);
        let prod_meta = ItemMeta::new(vid, ItemKind::Host);

        let weak_cred = Credential {
            label: Label::new("legacy-pw").unwrap(),
            username: None,
            secret: CredentialSecret::Password {
                password: SecretString::from("password123"),
            },
            replaces: None,
            newer: crate::Newer::default(),
        };
        let cred_meta = ItemMeta::new(vid, ItemKind::Credential);

        let hosts = [(prod_meta, prod)];
        let creds = [(cred_meta, weak_cred)];
        let report = audit_vault_health(&hosts, &creds);

        assert!(report.score < 100);
        assert_eq!(report.findings.len(), 3);
        let serialized = serde_json::to_string(&report).unwrap();
        assert!(!serialized.contains("password123"));
    }

    #[test]
    fn detects_jump_host_cycle() {
        let vid = VaultId::new();
        let meta_a = ItemMeta::new(vid, ItemKind::Host);
        let meta_b = ItemMeta::new(vid, ItemKind::Host);
        let mut a = Host::new(Label::new("a").unwrap(), Hostname::new("a.local").unwrap());
        let mut b = Host::new(Label::new("b").unwrap(), Hostname::new("b.local").unwrap());
        a.jump_hosts.push(meta_b.id);
        b.jump_hosts.push(meta_a.id);

        let hosts = [(meta_a, a), (meta_b, b)];
        let report = audit_vault_health(&hosts, &[]);
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.kind == HealthFindingKind::JumpHostCycle)
        );
    }

    #[test]
    fn hosts_with_a_password_can_switch_to_a_key_and_what_is_left_over_is_named() {
        let vault = crate::VaultId::new();
        let credential = |label: &str, secret, replaces| {
            (
                ItemMeta::new(vault, crate::ItemKind::Credential),
                Credential {
                    label: crate::Label::new(label).unwrap(),
                    username: None,
                    secret,
                    replaces,
                    newer: crate::Newer::default(),
                },
            )
        };
        let password = || CredentialSecret::Password {
            password: "Correct-Horse-Battery-9".into(),
        };
        let old = credential("root password", password(), None);
        let key = credential(
            "web key",
            CredentialSecret::PrivateKey {
                private_key: "PEM".into(),
                passphrase: None,
                certificate: None,
            },
            Some(old.0.id),
        );
        let host = |label: &str, credential| {
            let mut h = Host::new(
                crate::Label::new(label).unwrap(),
                crate::Hostname::new("web.example").unwrap(),
            );
            h.credential = Some(credential);
            (ItemMeta::new(vault, crate::ItemKind::Host), h)
        };
        let kinds = |hosts: &[(ItemMeta, Host)]| -> Vec<(HealthFindingKind, ItemId)> {
            let report = audit_vault_health(hosts, &[old.clone(), key.clone()]);
            assert!(!serde_json::to_string(&report).unwrap().contains("Horse"));
            report
                .findings
                .iter()
                .map(|f| (f.kind, f.item_id))
                .collect()
        };
        let (a, b) = (host("a", old.0.id), host("b", key.0.id));
        assert_eq!(
            kinds(&[a.clone(), b.clone()]),
            [(HealthFindingKind::SignsInWithPassword, a.0.id)]
        );
        assert_eq!(
            kinds(&[b]),
            [(HealthFindingKind::PasswordNoLongerUsed, old.0.id)]
        );
    }
}
