//! New host keys that a server announces before it starts to use them.
//!
//! OpenSSH lists all its host keys after the sign-in (`hostkeys-00@openssh.com`,
//! draft-miller-sshm-hostkey-update). The list proves nothing by itself. Only a key that the
//! server signed for on this connection, which an older trusted key opened, may be offered to the
//! user. Nothing here adds a key, and the rules for a changed key are untouched: a key that shows
//! up in a handshake without being known stays a hard stop.

use std::time::Duration;

use core_domain::{KnownHost, KnownHostMarker, Newer, Port, Timestamp};
use russh::keys::PublicKey;

use crate::hostkey::vault_entry_matches;
use crate::known_hosts::{HostMatcher, fingerprint_sha256_base64, normalize_host};
use crate::{
    HostKeyDecision, PresentedHostKey, TrustSnapshot, build_preferred_algorithms, evaluate_host_key,
};

/// More keys than this is no server that means well.
pub(crate) const MOST_KEYS: usize = 16;
/// How long a list may take after the sign-in, and then the proof.
pub(crate) const LIST_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const PROOF_TIMEOUT: Duration = Duration::from_secs(10);
const SHORTEST_RSA_BITS: u32 = 2048;

/// What the list means for what is trusted now.
#[derive(Debug, Default)]
pub(crate) struct KeyPlan {
    /// To be proven.
    pub new: Vec<PublicKey>,
    pub gone: Vec<KnownHost>,
}

/// What a server said about its keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Announcement {
    /// Keys to offer to the user.
    Update(Box<ProvenUpdate>),
    /// The server still has a key that the user revoked.
    HasRevoked {
        /// Fingerprint of that key.
        fingerprint: String,
    },
}

/// Keys that a server proved to have, over a connection that a trusted key opened, and saved keys
/// that it no longer lists. Only [`crate::Session::announced_keys`] makes one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvenUpdate {
    host: String,
    port: Port,
    opened_by: PresentedHostKey,
    new: Vec<KnownHost>,
    gone: Vec<KnownHost>,
}

impl ProvenUpdate {
    pub(crate) fn new(
        host: &str,
        port: Port,
        opened_by: PresentedHostKey,
        plan: KeyPlan,
        trust: &TrustSnapshot,
    ) -> Option<Self> {
        let new = plan
            .new
            .iter()
            .filter_map(|k| {
                let key = PresentedHostKey::of_key(k)?;
                let known = KnownHost {
                    pattern: host.to_owned(),
                    port,
                    algorithm: key.algorithm,
                    public_key: key.public_key,
                    marker: KnownHostMarker::Trusted,
                    added_at: Timestamp::now(),
                    comment: Some(format!("announced by {}", opened_by.fingerprint)),
                    server: trust.server_at(host, port),
                    newer: Newer::default(),
                };
                known.validate().ok()?;
                Some(known)
            })
            .collect::<Vec<_>>();
        (!new.is_empty() || !plan.gone.is_empty()).then(|| Self {
            host: host.to_owned(),
            port,
            opened_by,
            new,
            gone: plan.gone,
        })
    }

    /// The address that was dialled.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    #[must_use]
    pub fn port(&self) -> Port {
        self.port
    }

    /// Proven keys, ready to be saved once the user said yes.
    #[must_use]
    pub fn new_keys(&self) -> &[KnownHost] {
        &self.new
    }

    /// Saved keys that the server no longer has. Never remove them unasked: whoever stole one key
    /// of a server could make Acorn forget the others.
    #[must_use]
    pub fn gone_keys(&self) -> &[KnownHost] {
        &self.gone
    }

    /// Whether a key takes the place of another of its type, or a saved one is gone. Else these are
    /// only the server's keys of other types. Most servers have some, and nobody wants to be asked
    /// about that at each of them.
    #[must_use]
    pub fn worth_asking(&self, trust: &TrustSnapshot) -> bool {
        let known = trust.known_algorithms(&self.host, self.port);
        !self.gone.is_empty() || self.new.iter().any(|k| known.contains(&k.algorithm))
    }

    /// Whether the key that opened the connection is still trusted, and none of the new ones was
    /// revoked. The user may take a while to answer.
    #[must_use]
    pub fn still_holds(&self, trust: &TrustSnapshot) -> bool {
        let says = |key: &PresentedHostKey| evaluate_host_key(&self.host, self.port, key, trust);
        says(&self.opened_by) == HostKeyDecision::Trusted
            && self.new.iter().all(|k| {
                PresentedHostKey::from_raw(k.algorithm.clone(), k.public_key.clone())
                    .is_some_and(|k| !matches!(says(&k), HostKeyDecision::Revoked { .. }))
            })
    }
}

/// Whether this key, and not a certificate, a wildcard or another address, is why the server at
/// this very address is trusted.
fn trusted_by_its_own_key(
    host: &str,
    port: Port,
    fingerprint: &str,
    trust: &TrustSnapshot,
) -> bool {
    let name = normalize_host(host);
    let wild = |p: &str| p.contains(['*', '?']);
    trust.vault_known_hosts.iter().any(|k| {
        k.marker == KnownHostMarker::Trusted
            && !wild(&k.pattern)
            && vault_entry_matches(k, &name, port)
            && fingerprint_sha256_base64(&k.public_key).as_deref() == Some(fingerprint)
    }) || trust
        .user_known_hosts
        .matching(&name, port)
        .iter()
        .any(|e| {
            let plain = match &e.hosts {
                HostMatcher::Patterns(all) => !all.iter().any(|p| wild(&p.pattern)),
                HostMatcher::Hashed { .. } => true,
            };
            e.marker == KnownHostMarker::Trusted && plain && e.fingerprint == fingerprint
        })
}

/// An authority decides about the keys of this server, so its list doesn't.
fn has_an_authority(host: &str, port: Port, trust: &TrustSnapshot) -> bool {
    let name = normalize_host(host);
    trust
        .vault_known_hosts
        .iter()
        .any(|k| k.marker == KnownHostMarker::CertAuthority && vault_entry_matches(k, &name, port))
        || trust
            .user_known_hosts
            .matching(&name, port)
            .iter()
            .any(|e| e.marker == KnownHostMarker::CertAuthority)
}

/// A key that Acorn would accept in a handshake, and long enough.
fn acceptable(key: &PublicKey) -> bool {
    let algorithm = key.algorithm();
    let is_rsa = matches!(algorithm, russh::keys::Algorithm::Rsa { .. });
    let allowed = build_preferred_algorithms()
        .key
        .iter()
        .any(|a| *a == algorithm || (is_rsa && matches!(a, russh::keys::Algorithm::Rsa { .. })));
    let long_enough = key
        .key_data()
        .rsa()
        .is_none_or(|rsa| rsa.key_size() >= SHORTEST_RSA_BITS);
    allowed && long_enough
}

/// What to do about a list of announced keys. `opened_by` is the fingerprint of the key that this
/// connection was made with.
///
/// # Errors
/// The fingerprint of a listed key that is revoked. Then nothing on the list counts.
pub(crate) fn plan_key_update(
    host: &str,
    port: Port,
    opened_by: &str,
    announced: &[PublicKey],
    trust: &TrustSnapshot,
) -> Result<Option<KeyPlan>, String> {
    if announced.is_empty()
        || announced.len() > MOST_KEYS
        || has_an_authority(host, port, trust)
        || !trusted_by_its_own_key(host, port, opened_by, trust)
    {
        return Ok(None);
    }
    let mut seen = Vec::with_capacity(announced.len());
    let mut plan = KeyPlan::default();
    for key in announced {
        let Some(shown) = PresentedHostKey::of_key(key) else {
            return Ok(None);
        };
        match evaluate_host_key(host, port, &shown, trust) {
            HostKeyDecision::Revoked { fingerprint } => return Err(fingerprint),
            HostKeyDecision::Trusted => {}
            _ if acceptable(key) => plan.new.push(key.clone()),
            _ => {}
        }
        if seen.contains(&shown.fingerprint) {
            return Ok(None);
        }
        seen.push(shown.fingerprint);
    }
    // A server that doesn't list the key it just used is not to be believed.
    if !seen.iter().any(|f| f == opened_by) {
        return Ok(None);
    }
    let name = normalize_host(host);
    plan.gone = trust
        .vault_known_hosts
        .iter()
        .filter(|k| {
            k.marker == KnownHostMarker::Trusted
                && !k.pattern.contains(['*', '?'])
                && vault_entry_matches(k, &name, port)
                && fingerprint_sha256_base64(&k.public_key).is_some_and(|f| !seen.contains(&f))
        })
        .cloned()
        .collect();
    Ok((!plan.new.is_empty() || !plan.gone.is_empty()).then_some(plan))
}

/// Behind a jump host, `localhost` is another machine for each of them.
pub(crate) fn is_loopback(host: &str) -> bool {
    let name = normalize_host(host);
    name == "localhost"
        || name.ends_with(".localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use russh::keys::{Algorithm, EcdsaCurve, PrivateKey};

    use super::*;
    use crate::KnownHostsFile;

    const HOST: &str = "db.example";

    fn key(algorithm: Algorithm) -> PublicKey {
        PrivateKey::random(&mut rand::rng(), algorithm)
            .unwrap()
            .public_key()
            .clone()
    }
    fn ed() -> PublicKey {
        key(Algorithm::Ed25519)
    }
    fn fp(k: &PublicKey) -> String {
        PresentedHostKey::of_key(k).unwrap().fingerprint
    }
    fn saved(pattern: &str, k: &PublicKey, marker: KnownHostMarker) -> KnownHost {
        let k = PresentedHostKey::of_key(k).unwrap();
        KnownHost {
            pattern: pattern.into(),
            port: Port::SSH,
            algorithm: k.algorithm,
            public_key: k.public_key,
            marker,
            added_at: Timestamp::now(),
            comment: None,
            server: None,
            newer: Newer::default(),
        }
    }
    fn trust(keys: Vec<KnownHost>) -> TrustSnapshot {
        TrustSnapshot::from_vault(keys)
    }
    fn plan(
        by: &PublicKey,
        list: &[PublicKey],
        t: &TrustSnapshot,
    ) -> Result<Option<KeyPlan>, String> {
        plan_key_update(HOST, Port::SSH, &fp(by), list, t)
    }

    #[test]
    fn a_second_key_is_new_and_one_that_is_missing_is_gone() {
        let (now, next, old) = (ed(), ed(), ed());
        let t = trust(vec![
            saved(HOST, &now, KnownHostMarker::Trusted),
            saved(HOST, &old, KnownHostMarker::Trusted),
        ]);
        let p = plan(&now, &[now.clone(), next.clone()], &t)
            .unwrap()
            .unwrap();
        assert_eq!(p.new, [next]);
        assert_eq!(p.gone.len(), 1);
        assert_eq!(p.gone[0].public_key, t.vault_known_hosts[1].public_key);
        // Nothing to say when all is known.
        let t = trust(vec![saved(HOST, &now, KnownHostMarker::Trusted)]);
        assert!(
            plan(&now, std::slice::from_ref(&now), &t)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn only_a_key_saved_for_this_very_address_opens_the_way() {
        let (now, next) = (ed(), ed());
        let list = [now.clone(), next];
        for not_enough in [
            saved("*.example", &now, KnownHostMarker::Trusted),
            saved("other.example", &now, KnownHostMarker::Trusted),
        ] {
            assert!(
                plan(&now, &list, &trust(vec![not_enough]))
                    .unwrap()
                    .is_none()
            );
        }
        // An authority decides here, and the file of OpenSSH is as good as the vault.
        let t = trust(vec![
            saved(HOST, &now, KnownHostMarker::Trusted),
            saved("*", &ed(), KnownHostMarker::CertAuthority),
        ]);
        assert!(plan(&now, &list, &t).unwrap().is_none());
        let line = format!("{HOST} {}\n", now.to_openssh().unwrap());
        let file = KnownHostsFile::parse(&line);
        let t = TrustSnapshot::new(vec![], file);
        assert_eq!(plan(&now, &list, &t).unwrap().unwrap().new.len(), 1);
    }

    #[test]
    fn a_revoked_key_on_the_list_ends_it() {
        let (now, next, bad) = (ed(), ed(), ed());
        let t = trust(vec![
            saved(HOST, &now, KnownHostMarker::Trusted),
            saved(HOST, &bad, KnownHostMarker::Revoked),
        ]);
        let list = [now.clone(), next, bad.clone()];
        assert_eq!(plan(&now, &list, &t).unwrap_err(), fp(&bad));
    }

    #[test]
    fn strange_lists_are_ignored_whole() {
        let (now, next) = (ed(), ed());
        let t = trust(vec![saved(HOST, &now, KnownHostMarker::Trusted)]);
        let twice = [now.clone(), next.clone(), next.clone()];
        let without_its_own = [next];
        let many: Vec<_> = std::iter::once(now.clone())
            .chain((0..MOST_KEYS).map(|_| ed()))
            .collect();
        for list in [&twice[..], &without_its_own[..], &many[..], &[]] {
            assert!(plan(&now, list, &t).unwrap().is_none());
        }
    }

    #[test]
    fn only_a_key_of_the_same_type_is_a_replacement() {
        let now = ed();
        let t = trust(vec![saved(HOST, &now, KnownHostMarker::Trusted)]);
        let update = |next: PublicKey| {
            let p = plan(&now, &[now.clone(), next], &t).unwrap().unwrap();
            let by = PresentedHostKey::of_key(&now).unwrap();
            ProvenUpdate::new(HOST, Port::SSH, by, p, &t).unwrap()
        };
        let other_type = update(key(Algorithm::Ecdsa {
            curve: EcdsaCurve::NistP256,
        }));
        assert!(!other_type.worth_asking(&t));
        let same_type = update(ed());
        assert!(same_type.worth_asking(&t));
        assert!(same_type.still_holds(&t));
        let comment = same_type.new_keys()[0].comment.clone().unwrap();
        assert!(comment.ends_with(&fp(&now)), "{comment}");

        // While the user thinks, the old key is forgotten, or the new one revoked.
        assert!(!same_type.still_holds(&trust(vec![])));
        let mut revoked = same_type.new_keys()[0].clone();
        revoked.marker = KnownHostMarker::Revoked;
        let t = trust(vec![t.vault_known_hosts[0].clone(), revoked]);
        assert!(!same_type.still_holds(&t));
    }

    #[test]
    fn loopback_names_are_recognised() {
        for name in ["localhost", "127.0.0.1", "::1", "db.localhost"] {
            assert!(is_loopback(name), "{name}");
        }
        assert!(!is_loopback("10.0.0.1"));
    }
}
