//! Pure host-key verification policy.
//!
//! Combines trusted keys from the encrypted vault (`&[core_domain::KnownHost]`) and
//! the user's read-only `~/.ssh/known_hosts` ([`KnownHostsFile`]).
//!
//! Precedence rules:
//! 1. **Revoked anywhere wins** — even if the same key is marked `Trusted` elsewhere.
//! 2. Valid host certificate signed by a matching `@cert-authority` key → `Trusted`.
//! 3. Matching `Trusted` key for `(host, port)` → `Trusted`.
//! 4. Known keys exist for `(host, port)` but none match → `Mismatch` (hard fail).
//! 5. No known keys for `(host, port)` → `Unknown` (caller prompts user to confirm).

use std::time::{SystemTime, UNIX_EPOCH};

use core_domain::{Host, ItemId, KnownHost, KnownHostMarker, Port};
use russh::keys::{HashAlg, PublicKey, PublicKeyOrCertificate};

use crate::known_hosts::{
    KnownHostsFile, fingerprint_sha256_base64, normalize_host, single_pattern_matches,
    wildcard_match,
};

/// Outcome of evaluating a server's presented host key against a [`TrustSnapshot`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostKeyDecision {
    /// Server key (or its host certificate's CA) is trusted for this `(host, port)`.
    Trusted,
    /// No trusted key is recorded for this `(host, port)`.
    Unknown {
        /// OpenSSH `SHA256:...` fingerprint of the presented key.
        fingerprint: String,
        /// OpenSSH key algorithm name (e.g. `ssh-ed25519`).
        algorithm: String,
    },
    /// One or more trusted keys exist for this `(host, port)`, but none match the presented key.
    Mismatch {
        /// Fingerprints of all currently trusted keys for this `(host, port)`.
        known_fingerprints: Vec<String>,
        /// Fingerprint of the key presented by the server.
        presented_fingerprint: String,
        /// Algorithm of the key presented by the server.
        algorithm: String,
    },
    /// The presented key (or its signing CA) is explicitly marked `@revoked`.
    Revoked {
        /// Fingerprint of the revoked key.
        fingerprint: String,
    },
}

/// Certificate authority metadata when a server presents an OpenSSH host certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentedCertAuthority {
    /// CA key algorithm name.
    pub ca_algorithm: String,
    /// Base64-encoded CA public key blob.
    pub ca_public_key: String,
    /// OpenSSH `SHA256:...` fingerprint of the CA public key.
    pub ca_fingerprint: String,
    /// Whether the certificate is a valid host certificate for the target host at the current time.
    pub valid: bool,
}

/// A server's presented host key, normalized for policy evaluation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentedHostKey {
    /// OpenSSH key algorithm name (e.g. `ssh-ed25519`).
    pub algorithm: String,
    /// Base64-encoded public key blob (without algorithm prefix or comment).
    pub public_key: String,
    /// OpenSSH `SHA256:...` fingerprint.
    pub fingerprint: String,
    /// Present if the server presented an OpenSSH host certificate.
    pub cert_authority: Option<PresentedCertAuthority>,
}

impl PresentedHostKey {
    /// Construct from an OpenSSH algorithm name and base64-encoded public key blob.
    ///
    /// Returns `None` if `public_key_base64` is not valid base64.
    #[must_use]
    pub fn from_raw(
        algorithm: impl Into<String>,
        public_key_base64: impl Into<String>,
    ) -> Option<Self> {
        let public_key = public_key_base64.into();
        let fingerprint = fingerprint_sha256_base64(&public_key)?;
        Some(Self {
            algorithm: algorithm.into(),
            public_key,
            fingerprint,
            cert_authority: None,
        })
    }

    /// Extract a [`PresentedHostKey`] from a `russh` server key or host certificate.
    #[must_use]
    pub fn from_russh(presented: &PublicKeyOrCertificate, host: &str) -> Option<Self> {
        match presented {
            PublicKeyOrCertificate::PublicKey { key, .. } => Self::from_public_key(key, None),
            PublicKeyOrCertificate::Certificate(cert) => {
                let host_key = PublicKey::from(cert.public_key().clone());
                let ca_key = PublicKey::from(cert.signature_key().clone());
                let (ca_algorithm, ca_public_key) = split_openssh_pubkey(&ca_key)?;
                let ca_fingerprint = ca_key.fingerprint(HashAlg::Sha256).to_string();

                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let is_host_cert =
                    cert.cert_type() == russh::keys::ssh_key::certificate::CertType::Host;
                let time_valid = now_secs >= cert.valid_after() && now_secs <= cert.valid_before();
                let host_norm = normalize_host(host);
                let principals = cert.valid_principals();
                let principal_ok = principals.is_empty()
                    || principals
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&host_norm));
                let sig_ok = cert.verify_signature().is_ok();
                // A condition nobody here understands can't be checked. No host option exists yet.
                let unconditional = cert.critical_options().is_empty();

                let ca = PresentedCertAuthority {
                    ca_algorithm,
                    ca_public_key,
                    ca_fingerprint,
                    valid: is_host_cert && time_valid && principal_ok && sig_ok && unconditional,
                };
                Self::from_public_key(&host_key, Some(ca))
            }
        }
    }

    /// A plain key, without a certificate.
    pub(crate) fn of_key(key: &PublicKey) -> Option<Self> {
        Self::from_public_key(key, None)
    }

    fn from_public_key(
        key: &PublicKey,
        cert_authority: Option<PresentedCertAuthority>,
    ) -> Option<Self> {
        let (algorithm, public_key) = split_openssh_pubkey(key)?;
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        Some(Self {
            algorithm,
            public_key,
            fingerprint,
            cert_authority,
        })
    }
}

fn split_openssh_pubkey(key: &PublicKey) -> Option<(String, String)> {
    let openssh = key.to_openssh().ok()?;
    let mut parts = openssh.split_whitespace();
    let alg = parts.next()?.to_owned();
    let blob = parts.next()?.to_owned();
    Some((alg, blob))
}

/// Snapshot of host-key trust sources passed into [`evaluate_host_key`] and [`crate::connect`].
#[derive(Clone, Debug, Default)]
pub struct TrustSnapshot {
    /// Host keys stored in the user's encrypted vault.
    pub vault_known_hosts: Vec<KnownHost>,
    /// Read-only parsed user `~/.ssh/known_hosts`.
    pub user_known_hosts: KnownHostsFile,
    /// The saved hosts on the way, with their addresses and port.
    servers: Vec<(ItemId, Vec<String>, Port)>,
}

impl TrustSnapshot {
    /// Empty trust snapshot (every host will be [`HostKeyDecision::Unknown`]).
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Construct from vault [`KnownHost`] entries and a parsed [`KnownHostsFile`].
    #[must_use]
    pub fn new(vault_known_hosts: Vec<KnownHost>, user_known_hosts: KnownHostsFile) -> Self {
        Self {
            vault_known_hosts,
            user_known_hosts,
            servers: Vec::new(),
        }
    }

    /// Construct with vault entries only (empty user `known_hosts`).
    #[must_use]
    pub fn from_vault(vault_known_hosts: Vec<KnownHost>) -> Self {
        Self {
            vault_known_hosts,
            user_known_hosts: KnownHostsFile::empty(),
            servers: Vec::new(),
        }
    }

    /// Treat all addresses of each of these hosts as one machine. A key trusted for one of them is
    /// the only one accepted at the others.
    #[must_use]
    pub fn with_addresses_of<'a>(
        mut self,
        hosts: impl IntoIterator<Item = &'a (ItemId, Host)>,
    ) -> Self {
        for (id, host) in hosts {
            let names = host.addresses().map(|a| normalize_host(a.as_str()));
            self.servers.push((*id, names.collect(), host.port));
        }
        self
    }

    fn servers_at(
        &self,
        host: &str,
        port: Port,
    ) -> impl Iterator<Item = &(ItemId, Vec<String>, Port)> {
        let name = normalize_host(host);
        self.servers
            .iter()
            .filter(move |(_, names, at)| *at == port && names.contains(&name))
    }

    /// The saved host at this address, if it is one of those on the way.
    #[must_use]
    pub fn server_at(&self, host: &str, port: Port) -> Option<ItemId> {
        self.servers_at(host, port).next().map(|(id, ..)| *id)
    }

    /// Whether `key` was accepted for the very server at this address. Without that, it says
    /// nothing about another address: two networks may both have a 192.168.1.10.
    fn vouches(&self, key: &KnownHost, host: &str, port: Port) -> bool {
        vault_entry_matches(key, &normalize_host(host), port)
            || key
                .server
                .is_some_and(|s| self.servers_at(host, port).any(|(id, ..)| *id == s))
    }

    /// Key types that a server at this address is known by. Asking for these first finds the
    /// trusted key of a server that has several.
    #[must_use]
    pub fn known_algorithms(&self, host: &str, port: Port) -> Vec<String> {
        let vault = self
            .vault_known_hosts
            .iter()
            .filter(|k| k.marker == KnownHostMarker::Trusted && self.vouches(k, host, port))
            .map(|k| k.algorithm.clone());
        let user = self
            .user_known_hosts
            .matching(&normalize_host(host), port)
            .into_iter()
            .filter(|e| e.marker == KnownHostMarker::Trusted)
            .map(|e| e.algorithm.clone());
        vault.chain(user).collect()
    }

    /// `host` itself, then the other addresses of the same machine.
    fn names_of(&self, host: &str, port: Port) -> Vec<String> {
        let mut names = vec![normalize_host(host)];
        for (_, group, _) in self.servers_at(host, port) {
            for name in group {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        names
    }
}

/// Evaluate a server's presented host key against `trust` for `(host, port)`.
///
/// Pure function: performs no I/O and never auto-accepts a mismatch.
#[must_use]
pub fn evaluate_host_key(
    host: &str,
    port: Port,
    presented: &PresentedHostKey,
    trust: &TrustSnapshot,
) -> HostKeyDecision {
    let names = trust.names_of(host, port);
    let host_norm = &names[0];
    let vault_matches = |kh: &KnownHost| names.iter().any(|n| vault_entry_matches(kh, n, port));
    let user_entries: Vec<_> = names
        .iter()
        .flat_map(|n| trust.user_known_hosts.matching(n, port))
        .collect();

    // 1. Revoked anywhere wins (check both vault and user known_hosts).
    for kh in &trust.vault_known_hosts {
        if kh.marker == KnownHostMarker::Revoked
            && vault_matches(kh)
            && let Some(fp) = fingerprint_sha256_base64(&kh.public_key)
        {
            if fp == presented.fingerprint {
                return HostKeyDecision::Revoked { fingerprint: fp };
            }
            if let Some(ca) = &presented.cert_authority
                && fp == ca.ca_fingerprint
            {
                return HostKeyDecision::Revoked { fingerprint: fp };
            }
        }
    }
    for entry in &user_entries {
        if entry.marker == KnownHostMarker::Revoked {
            if entry.fingerprint == presented.fingerprint {
                return HostKeyDecision::Revoked {
                    fingerprint: entry.fingerprint.clone(),
                };
            }
            if let Some(ca) = &presented.cert_authority
                && entry.fingerprint == ca.ca_fingerprint
            {
                return HostKeyDecision::Revoked {
                    fingerprint: entry.fingerprint.clone(),
                };
            }
        }
    }

    // 2. Host certificate signed by a trusted @cert-authority, for this very address.
    if let Some(ca) = &presented.cert_authority
        && ca.valid
    {
        let ca_trusted_vault = trust.vault_known_hosts.iter().any(|kh| {
            kh.marker == KnownHostMarker::CertAuthority
                && vault_entry_matches(kh, host_norm, port)
                && fingerprint_sha256_base64(&kh.public_key).as_deref()
                    == Some(ca.ca_fingerprint.as_str())
        });
        let ca_trusted_user = trust
            .user_known_hosts
            .matching(host_norm, port)
            .into_iter()
            .any(|e| {
                e.marker == KnownHostMarker::CertAuthority && e.fingerprint == ca.ca_fingerprint
            });
        if ca_trusted_vault || ca_trusted_user {
            return HostKeyDecision::Trusted;
        }
    }

    // 3. Trusted host keys matching (host, port).
    let mut known_fingerprints = Vec::new();
    // The same key at another address, from a time or a place that says nothing about this one.
    let mut seen_elsewhere = false;
    for kh in &trust.vault_known_hosts {
        if kh.marker == KnownHostMarker::Trusted
            && vault_matches(kh)
            && let Some(fp) = fingerprint_sha256_base64(&kh.public_key)
        {
            if fp == presented.fingerprint {
                if trust.vouches(kh, host, port) {
                    return HostKeyDecision::Trusted;
                }
                seen_elsewhere = true;
                continue;
            }
            if !known_fingerprints.contains(&fp) {
                known_fingerprints.push(fp);
            }
        }
    }
    let own_entries: Vec<_> = trust
        .user_known_hosts
        .matching(host_norm, port)
        .into_iter()
        .filter(|e| e.marker == KnownHostMarker::Trusted)
        .collect();
    for entry in &user_entries {
        if entry.marker == KnownHostMarker::Trusted {
            if entry.fingerprint == presented.fingerprint {
                if own_entries
                    .iter()
                    .any(|o| o.fingerprint == entry.fingerprint)
                {
                    return HostKeyDecision::Trusted;
                }
                seen_elsewhere = true;
                continue;
            }
            if !known_fingerprints.contains(&entry.fingerprint) {
                known_fingerprints.push(entry.fingerprint.clone());
            }
        }
    }

    if known_fingerprints.is_empty() || (seen_elsewhere && !has_own_key(trust, host, port)) {
        HostKeyDecision::Unknown {
            fingerprint: presented.fingerprint.clone(),
            algorithm: presented.algorithm.clone(),
        }
    } else {
        HostKeyDecision::Mismatch {
            known_fingerprints,
            presented_fingerprint: presented.fingerprint.clone(),
            algorithm: presented.algorithm.clone(),
        }
    }
}

/// Whether a key is known for this very address.
fn has_own_key(trust: &TrustSnapshot, host: &str, port: Port) -> bool {
    !trust.known_algorithms(host, port).is_empty()
}

pub(crate) fn vault_entry_matches(kh: &KnownHost, host_norm: &str, port: Port) -> bool {
    let pat_lower = kh.pattern.to_ascii_lowercase();
    // Wildcard `*` matches any host and any port when marker is Revoked or CertAuthority
    // (or if port matches).
    if pat_lower == "*" && kh.marker != KnownHostMarker::Trusted {
        return true;
    }
    if pat_lower.starts_with('[') {
        return single_pattern_matches(&pat_lower, host_norm, port);
    }
    kh.port == port && wildcard_match(&pat_lower, host_norm)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use core_domain::Timestamp;
    use russh::keys::ssh_key::certificate::{Builder, CertType};

    use super::*;

    const KEY_A: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
    // Distinct valid base64 key blob (last byte changed)
    const KEY_B: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJm";
    const KEY_CA: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJn";

    fn kh(pattern: &str, port: Port, key: &str, marker: KnownHostMarker) -> KnownHost {
        KnownHost {
            pattern: pattern.into(),
            port,
            algorithm: "ssh-ed25519".into(),
            public_key: key.into(),
            marker,
            added_at: Timestamp(1),
            comment: None,
            server: None,
            newer: core_domain::Newer::default(),
        }
    }

    fn at_two_addresses() -> (ItemId, Host) {
        let name = |n: &str| core_domain::Hostname::new(n).unwrap();
        let label = core_domain::Label::new("nas").unwrap();
        let mut host = Host::new(label, name("nas.lan"));
        host.other_addresses = vec![name("100.64.0.7")];
        (ItemId::new(), host)
    }

    #[test]
    fn a_key_counts_at_every_address_of_the_same_server() {
        let port = Port::SSH;
        let nas = at_two_addresses();
        let mut known = kh("nas.lan", port, KEY_A, KnownHostMarker::Trusted);
        known.server = Some(nas.0);
        let trust = TrustSnapshot::from_vault(vec![known]).with_addresses_of([&nas]);
        assert_eq!(trust.server_at("100.64.0.7", port), Some(nas.0));
        let a = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        let b = PresentedHostKey::from_raw("ssh-ed25519", KEY_B).unwrap();
        let at = |host: &str, key| evaluate_host_key(host, port, key, &trust);
        assert_eq!(at("100.64.0.7", &a), HostKeyDecision::Trusted);
        // Somebody else's machine in another network. Never "new here, go on?".
        assert!(matches!(
            at("100.64.0.7", &b),
            HostKeyDecision::Mismatch { .. }
        ));
        // Another server is still asked about.
        assert!(matches!(
            at("other.lan", &a),
            HostKeyDecision::Unknown { .. }
        ));
        let elsewhere = Port::new(2222).unwrap();
        assert!(matches!(
            evaluate_host_key("100.64.0.7", elsewhere, &a, &trust),
            HostKeyDecision::Unknown { .. }
        ));
    }

    #[test]
    fn a_key_of_another_machine_at_a_private_address_vouches_for_nothing() {
        let port = Port::SSH;
        let nas = at_two_addresses();
        let a = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        // Accepted in another network, for nothing that is saved, or for another saved host.
        for server in [None, Some(ItemId::new())] {
            let mut elsewhere = kh("100.64.0.7", port, KEY_A, KnownHostMarker::Trusted);
            elsewhere.server = server;
            let trust =
                TrustSnapshot::from_vault(vec![elsewhere.clone()]).with_addresses_of([&nas]);
            let at = evaluate_host_key("nas.lan", port, &a, &trust);
            assert!(matches!(at, HostKeyDecision::Unknown { .. }), "{at:?}");
            // Not even a question if the name has a key of its own.
            let own = kh("nas.lan", port, KEY_B, KnownHostMarker::Trusted);
            let trust = TrustSnapshot::from_vault(vec![elsewhere, own]).with_addresses_of([&nas]);
            let at = evaluate_host_key("nas.lan", port, &a, &trust);
            assert!(matches!(at, HostKeyDecision::Mismatch { .. }), "{at:?}");
        }
        let file = KnownHostsFile::parse(&format!("100.64.0.7 ssh-ed25519 {KEY_A}\n"));
        let trust = TrustSnapshot::new(vec![], file).with_addresses_of([&nas]);
        let at = evaluate_host_key("nas.lan", port, &a, &trust);
        assert!(matches!(at, HostKeyDecision::Unknown { .. }), "{at:?}");
        let at = evaluate_host_key("100.64.0.7", port, &a, &trust);
        assert_eq!(at, HostKeyDecision::Trusted);
    }

    #[test]
    fn a_revoked_key_is_revoked_at_every_address() {
        let port = Port::SSH;
        let known = kh("nas.lan", port, KEY_A, KnownHostMarker::Revoked);
        let trust = TrustSnapshot::from_vault(vec![known]).with_addresses_of([&at_two_addresses()]);
        let a = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        assert!(matches!(
            evaluate_host_key("100.64.0.7", port, &a, &trust),
            HostKeyDecision::Revoked { .. }
        ));
    }

    #[test]
    fn first_seen_returns_unknown() {
        let presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        let decision = evaluate_host_key(
            "web.example",
            Port::SSH,
            &presented,
            &TrustSnapshot::empty(),
        );
        assert_eq!(
            decision,
            HostKeyDecision::Unknown {
                fingerprint: presented.fingerprint,
                algorithm: "ssh-ed25519".into(),
            }
        );
    }

    #[test]
    fn trusted_in_vault_or_user_known_hosts() {
        let presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();

        let vault_trust = TrustSnapshot::from_vault(vec![kh(
            "web.example",
            Port::SSH,
            KEY_A,
            KnownHostMarker::Trusted,
        )]);
        assert_eq!(
            evaluate_host_key("web.example", Port::SSH, &presented, &vault_trust),
            HostKeyDecision::Trusted
        );

        let user_file = KnownHostsFile::parse(&format!("web.example ssh-ed25519 {KEY_A}\n"));
        let user_trust = TrustSnapshot::new(vec![], user_file);
        assert_eq!(
            evaluate_host_key("web.example", Port::SSH, &presented, &user_trust),
            HostKeyDecision::Trusted
        );
    }

    #[test]
    fn mismatch_never_auto_accepts_and_lists_known_fingerprints() {
        let presented_b = PresentedHostKey::from_raw("ssh-ed25519", KEY_B).unwrap();
        let fp_a = fingerprint_sha256_base64(KEY_A).unwrap();

        let trust = TrustSnapshot::from_vault(vec![kh(
            "web.example",
            Port::SSH,
            KEY_A,
            KnownHostMarker::Trusted,
        )]);
        let decision = evaluate_host_key("web.example", Port::SSH, &presented_b, &trust);
        assert_eq!(
            decision,
            HostKeyDecision::Mismatch {
                known_fingerprints: vec![fp_a],
                presented_fingerprint: presented_b.fingerprint,
                algorithm: "ssh-ed25519".into(),
            }
        );
    }

    #[test]
    fn revoked_wins_over_trusted_everywhere() {
        let presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();

        // Trusted in vault, revoked in user known_hosts with wildcard `*`.
        let user_file = KnownHostsFile::parse(&format!("@revoked * ssh-ed25519 {KEY_A}\n"));
        let trust = TrustSnapshot::new(
            vec![kh(
                "web.example",
                Port::SSH,
                KEY_A,
                KnownHostMarker::Trusted,
            )],
            user_file,
        );
        assert_eq!(
            evaluate_host_key("web.example", Port::SSH, &presented, &trust),
            HostKeyDecision::Revoked {
                fingerprint: presented.fingerprint.clone(),
            }
        );

        // Trusted in user known_hosts, revoked in vault.
        let user_file2 = KnownHostsFile::parse(&format!("web.example ssh-ed25519 {KEY_A}\n"));
        let trust2 = TrustSnapshot::new(
            vec![kh("*", Port::SSH, KEY_A, KnownHostMarker::Revoked)],
            user_file2,
        );
        assert_eq!(
            evaluate_host_key("web.example", Port::new(2222).unwrap(), &presented, &trust2),
            HostKeyDecision::Revoked {
                fingerprint: presented.fingerprint,
            }
        );
    }

    #[test]
    fn cert_authority_trusts_valid_cert_and_rejects_invalid_or_revoked_ca() {
        let ca_fp = fingerprint_sha256_base64(KEY_CA).unwrap();
        let mut presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        presented.cert_authority = Some(PresentedCertAuthority {
            ca_algorithm: "ssh-ed25519".into(),
            ca_public_key: KEY_CA.into(),
            ca_fingerprint: ca_fp.clone(),
            valid: true,
        });

        let user_file =
            KnownHostsFile::parse(&format!("@cert-authority *.example ssh-ed25519 {KEY_CA}\n"));
        let trust = TrustSnapshot::new(vec![], user_file.clone());
        assert_eq!(
            evaluate_host_key("web.example", Port::SSH, &presented, &trust),
            HostKeyDecision::Trusted
        );

        // Revoking the CA key overrides @cert-authority.
        let revoked_ca_trust = TrustSnapshot::new(
            vec![kh("*", Port::SSH, KEY_CA, KnownHostMarker::Revoked)],
            user_file.clone(),
        );
        assert_eq!(
            evaluate_host_key("web.example", Port::SSH, &presented, &revoked_ca_trust),
            HostKeyDecision::Revoked { fingerprint: ca_fp }
        );

        // Invalid certificate (e.g. expired or wrong principal) is NOT trusted by CA.
        presented.cert_authority.as_mut().unwrap().valid = false;
        assert!(matches!(
            evaluate_host_key("web.example", Port::SSH, &presented, &trust),
            HostKeyDecision::Unknown { .. }
        ));
    }

    fn new_key() -> russh::keys::PrivateKey {
        russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap()
    }

    fn b64(key: &PublicKey) -> String {
        split_openssh_pubkey(key).unwrap().1
    }

    /// A host key with a certificate that `ca` signed for `web.example`.
    fn certificate(
        ca: &russh::keys::PrivateKey,
        cert_type: CertType,
        (from, until): (u64, u64),
        principal: &str,
    ) -> PresentedHostKey {
        certificate_with(ca, cert_type, (from, until), principal, None)
    }

    fn certificate_with(
        ca: &russh::keys::PrivateKey,
        cert_type: CertType,
        (from, until): (u64, u64),
        principal: &str,
        critical_option: Option<&str>,
    ) -> PresentedHostKey {
        let host = new_key();
        let mut cert = Builder::new(
            vec![7; 16],
            host.public_key().key_data().clone(),
            from,
            until,
        )
        .unwrap();
        cert.cert_type(cert_type).unwrap();
        cert.valid_principal(principal).unwrap();
        if let Some(name) = critical_option {
            cert.critical_option(name, "").unwrap();
        }
        let cert = PublicKeyOrCertificate::Certificate(cert.sign(ca).unwrap());
        let presented = PresentedHostKey::from_russh(&cert, "Web.Example").unwrap();
        assert_eq!(presented.public_key, b64(host.public_key()));
        assert_eq!(presented.algorithm, "ssh-ed25519");
        presented
    }

    /// Found by mutation testing: nothing noticed when one of these checks was dropped.
    #[test]
    fn a_certificate_counts_only_when_everything_about_it_is_right() {
        let ca = new_key();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let good = (now - 60, now + 3600);
        let trust = TrustSnapshot::from_vault(vec![kh(
            "web.example",
            Port::SSH,
            &b64(ca.public_key()),
            KnownHostMarker::CertAuthority,
        )]);
        let trusted = |p: &PresentedHostKey| {
            evaluate_host_key("web.example", Port::SSH, p, &trust) == HostKeyDecision::Trusted
        };

        let right = certificate(&ca, CertType::Host, good, "web.example");
        assert!(trusted(&right));

        for (why, wrong) in [
            (
                "signed by somebody else",
                certificate(&new_key(), CertType::Host, good, "web.example"),
            ),
            (
                "made for a person, not a server",
                certificate(&ca, CertType::User, good, "web.example"),
            ),
            (
                "made for another server",
                certificate(&ca, CertType::Host, good, "db.example"),
            ),
            (
                "run out",
                certificate(&ca, CertType::Host, (now - 7200, now - 3600), "web.example"),
            ),
            (
                "not valid yet",
                certificate(&ca, CertType::Host, (now + 3600, now + 7200), "web.example"),
            ),
            (
                "it has a condition we don't know",
                certificate_with(&ca, CertType::Host, good, "web.example", Some("only-if")),
            ),
        ] {
            assert!(!trusted(&wrong), "accepted although {why}");
        }

        // The authority has to be saved as one, and for this server and port.
        for (pattern, port, marker) in [
            ("web.example", Port::SSH, KnownHostMarker::Trusted),
            ("db.example", Port::SSH, KnownHostMarker::CertAuthority),
            (
                "web.example",
                Port::new(2222).unwrap(),
                KnownHostMarker::CertAuthority,
            ),
        ] {
            let trust =
                TrustSnapshot::from_vault(vec![kh(pattern, port, &b64(ca.public_key()), marker)]);
            assert_ne!(
                evaluate_host_key("web.example", Port::SSH, &right, &trust),
                HostKeyDecision::Trusted
            );
        }
    }

    #[test]
    fn an_authority_revoked_in_known_hosts_is_not_believed() {
        let ca = new_key();
        let mut trust = TrustSnapshot::from_vault(vec![kh(
            "*",
            Port::SSH,
            &b64(ca.public_key()),
            KnownHostMarker::CertAuthority,
        )]);
        trust.user_known_hosts = KnownHostsFile::parse(&format!(
            "@revoked * ssh-ed25519 {}\n",
            b64(ca.public_key())
        ));
        let presented = certificate(&ca, CertType::Host, (0, u64::MAX - 1), "web.example");
        assert!(matches!(
            evaluate_host_key("web.example", Port::SSH, &presented, &trust),
            HostKeyDecision::Revoked { .. }
        ));
    }

    #[test]
    fn a_plain_server_key_is_read_as_openssh_writes_it() {
        let key = new_key().public_key().clone();
        let fingerprint = key.fingerprint(HashAlg::Sha256).to_string();
        let raw = PresentedHostKey::from_raw("ssh-ed25519", b64(&key)).unwrap();
        let read = PresentedHostKey::from_public_key(&key, None).unwrap();
        assert_eq!(read, raw);
        assert_eq!(read.fingerprint, fingerprint);
    }

    #[test]
    fn a_star_does_not_trust_every_port() {
        let presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        let trust =
            TrustSnapshot::from_vault(vec![kh("*", Port::SSH, KEY_A, KnownHostMarker::Trusted)]);
        assert!(matches!(
            evaluate_host_key("web.example", Port::new(2222).unwrap(), &presented, &trust),
            HostKeyDecision::Unknown { .. }
        ));
    }

    #[test]
    fn a_key_saved_twice_is_listed_once() {
        let presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_B).unwrap();
        let twice = kh("web.example", Port::SSH, KEY_A, KnownHostMarker::Trusted);
        let trust = TrustSnapshot::from_vault(vec![twice.clone(), twice]);
        let HostKeyDecision::Mismatch {
            known_fingerprints, ..
        } = evaluate_host_key("web.example", Port::SSH, &presented, &trust)
        else {
            panic!("a different key must be a mismatch");
        };
        assert_eq!(known_fingerprints.len(), 1);
    }

    #[test]
    fn port_distinction_prevents_cross_port_trust() {
        let presented = PresentedHostKey::from_raw("ssh-ed25519", KEY_A).unwrap();
        let trust = TrustSnapshot::from_vault(vec![kh(
            "web.example",
            Port::SSH,
            KEY_A,
            KnownHostMarker::Trusted,
        )]);
        assert!(matches!(
            evaluate_host_key("web.example", Port::new(2222).unwrap(), &presented, &trust),
            HostKeyDecision::Unknown { .. }
        ));
    }
}
