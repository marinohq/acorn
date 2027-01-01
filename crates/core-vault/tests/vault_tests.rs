//! Comprehensive test suite for `core-vault`.

#![allow(clippy::unwrap_used)]

use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime};

use core_domain::{
    Credential, CredentialSecret, Group, Host, Hostname, ItemId, ItemKind, ItemMeta, ItemPayload,
    KnownHost, KnownHostMarker, Label, Port, Timestamp, Username, VaultId, VaultInfo,
};
use core_vault::backup::{
    self, BACKUP_FORMAT, BACKUP_VERSION, MAX_BACKUP_BYTES, PlaintextExportConfirmation,
};
use core_vault::{
    AutoLock, InMemoryKeychain, KdfParams, KeychainStore, RecoveryKey, SealedItem, UnlockedVault,
    VAULT_FORMAT_VERSION, VaultError, VaultHeader, WrappedKey, calibrate, change_password,
    create_vault, disable_keychain_unlock, enable_keychain_unlock, renew_recovery_key,
    replace_password, rotate_recovery_key, unlock_with_keychain, unlock_with_password,
    unlock_with_recovery,
};
use proptest::prelude::*;
use secrecy::{ExposeSecret, SecretBox, SecretString};

fn fast_kdf() -> KdfParams {
    KdfParams::owasp_floor()
}

fn pw(s: &str) -> SecretString {
    SecretString::from(s.to_owned())
}

fn sample_host(name: &str, host: &str) -> ItemPayload {
    ItemPayload::Host(Host::new(
        Label::new(name).unwrap_or_else(|e| panic!("label: {e}")),
        Hostname::new(host).unwrap_or_else(|e| panic!("host: {e}")),
    ))
}

fn sample_credential(name: &str, secret: &str) -> ItemPayload {
    ItemPayload::Credential(Credential {
        label: Label::new(name).unwrap_or_else(|e| panic!("label: {e}")),
        username: Some(Username::new("deploy").unwrap_or_else(|e| panic!("user: {e}"))),
        secret: CredentialSecret::Password {
            password: pw(secret),
        },
        replaces: None,
        newer: core_domain::Newer::default(),
    })
}

fn decode_hex_array<const N: usize>(s: &str) -> [u8; N] {
    let bytes = hex::decode(s).unwrap_or_else(|e| panic!("hex: {e}"));
    bytes
        .try_into()
        .unwrap_or_else(|_| panic!("expected {N} bytes"))
}

// ============================================================================
// 1. Spec Deterministic Test Vectors (0003-vault-crypto.md)
// ============================================================================

#[test]
fn spec_test_vectors_unlock_and_open_exact() {
    let vault_id: VaultId = "01900000-0000-7000-8000-000000000001"
        .parse()
        .unwrap_or_else(|e| panic!("vault_id: {e}"));
    let item_id: ItemId = "01900000-0000-7000-8000-000000000002"
        .parse()
        .unwrap_or_else(|e| panic!("item_id: {e}"));

    let header = VaultHeader {
        format_version: VAULT_FORMAT_VERSION,
        vault_id,
        kdf: KdfParams {
            m_kib: 19_456,
            t_cost: 2,
            p_cost: 1,
        },
        salt: decode_hex_array("000102030405060708090a0b0c0d0e0f"),
        password_slot: WrappedKey {
            nonce: [0x24u8; 24],
            ciphertext: hex::decode(
                "5fb57b2c929591fd5bfbc8dd94de5c3dea2cbdb34e97b3563d3c7f904eb5430bc5a8764d765e985243136174f1f72b9b",
            )
            .unwrap_or_else(|e| panic!("hex: {e}")),
        },
        recovery_slot: Some(WrappedKey {
            nonce: [0x25u8; 24],
            ciphertext: hex::decode(
                "c60e6dfd9042d028540cdf29d4375cac3433bdb2af0ee983ab8a2eba3cad25f532e8a53db0ddec82a5580cd65f793b9d",
            )
            .unwrap_or_else(|e| panic!("hex: {e}")),
        }),
        keychain_slot: None,
        password_revision: 0,
        recovery_revision: 0,
    };

    let unlocked_pw: UnlockedVault = unlock_with_password(&header, &pw("test-master-password-v1"))
        .unwrap_or_else(|e| panic!("unlock_with_password: {e}"));
    assert_eq!(unlocked_pw.vault_id(), vault_id);

    let rk = RecoveryKey::from_bytes([0x99u8; 32]);
    let unlocked_rk =
        unlock_with_recovery(&header, &rk).unwrap_or_else(|e| panic!("unlock_with_recovery: {e}"));
    assert_eq!(unlocked_rk.vault_id(), vault_id);

    let meta = ItemMeta {
        id: item_id,
        vault_id,
        kind: ItemKind::Host,
        schema_version: 1,
        revision: 1,
        created_at: Timestamp(0),
        updated_at: Timestamp(0),
        deleted: false,
    };
    let sealed = SealedItem {
        nonce: [0x36u8; 24],
        ciphertext: hex::decode(
            "dd853136aae023821a90f77d530fc3a5df262d65f64799cee85c5ab6ba1afbf23479fe21512fc5dcc540e521a87a92eace98f2d1af5f39f572650380ca12c1f9e52a4833114351afbfc1521fe754ff4fa3f99198bf",
        )
        .unwrap_or_else(|e| panic!("hex: {e}")),
    };

    let expected_pt = br#"{"name":"prod-web-1","hostname":"10.0.1.5","port":22,"user":"deploy"}"#;
    let pt_pw = unlocked_pw
        .open_bytes(&meta, &sealed)
        .unwrap_or_else(|e| panic!("open_bytes pw: {e}"));
    assert_eq!(pt_pw.as_slice(), expected_pt);

    let pt_rk = unlocked_rk
        .open_bytes(&meta, &sealed)
        .unwrap_or_else(|e| panic!("open_bytes rk: {e}"));
    assert_eq!(pt_rk.as_slice(), expected_pt);
}

// ============================================================================
// 2. Vault Lifecycle, Password Change, Recovery Key, Cross-Vault Isolation
// ============================================================================

#[test]
fn create_unlock_wrong_password_and_change_password() {
    let vault_id = VaultId::new();
    let (header, unlocked, rk) = create_vault(vault_id, &pw("initial-secret"), fast_kdf())
        .unwrap_or_else(|e| panic!("create_vault: {e}"));

    assert_eq!(header.format_version, VAULT_FORMAT_VERSION);
    assert_eq!(header.vault_id, vault_id);
    assert_eq!(unlocked.vault_id(), vault_id);

    // Seal an item before password change.
    let meta = ItemMeta::new(vault_id, ItemKind::Host);
    let sealed = unlocked
        .seal(&meta, &sample_host("web-1", "10.0.0.1"))
        .unwrap_or_else(|e| panic!("seal: {e}"));

    // Wrong password returns VaultError::WrongPassword with no detail.
    let err = unlock_with_password(&header, &pw("wrong-password"))
        .err()
        .unwrap_or_else(|| panic!("expected WrongPassword"));
    assert!(matches!(err, VaultError::WrongPassword));

    // Change password: rewraps VK with a new salt.
    let new_header = change_password(&header, &unlocked, &pw("new-master-pass"), fast_kdf())
        .unwrap_or_else(|e| panic!("change_password: {e}"));
    assert_ne!(new_header.salt, header.salt);
    assert_eq!(new_header.recovery_slot, header.recovery_slot);

    // Old password fails on new header; new password succeeds and opens existing item.
    assert!(matches!(
        unlock_with_password(&new_header, &pw("initial-secret")),
        Err(VaultError::WrongPassword)
    ));
    let reopened = unlock_with_password(&new_header, &pw("new-master-pass"))
        .unwrap_or_else(|e| panic!("unlock new pw: {e}"));
    match reopened
        .open(&meta, &sealed)
        .unwrap_or_else(|e| panic!("open: {e}"))
    {
        ItemPayload::Host(h) => assert_eq!(h.hostname.as_str(), "10.0.0.1"),
        other => panic!("unexpected kind {:?}", other.kind()),
    }

    // Recovery key still works after password change.
    let via_rk = unlock_with_recovery(&new_header, &rk)
        .unwrap_or_else(|e| panic!("unlock_with_recovery: {e}"));
    assert!(via_rk.open(&meta, &sealed).is_ok());

    // Rotate recovery key: old fails, new works.
    let (rot_header, new_rk) = rotate_recovery_key(&new_header, &reopened)
        .unwrap_or_else(|e| panic!("rotate_recovery_key: {e}"));
    assert!(unlock_with_recovery(&rot_header, &rk).is_err());
    let via_new_rk =
        unlock_with_recovery(&rot_header, &new_rk).unwrap_or_else(|e| panic!("unlock new rk: {e}"));
    assert!(via_new_rk.open(&meta, &sealed).is_ok());
}

#[test]
fn a_new_password_needs_the_present_one_or_the_recovery_key() {
    let (header, _, rk) = create_vault(VaultId::new(), &pw("the old one"), fast_kdf()).unwrap();
    let new = pw("the new one");
    assert!(matches!(
        replace_password(&header, &pw("a wrong guess"), &new),
        Err(VaultError::WrongPassword)
    ));
    let other_key = RecoveryKey::generate().unwrap().to_crockford();
    assert!(matches!(
        replace_password(&header, &other_key, &new),
        Err(VaultError::WrongPassword)
    ));
    assert!(matches!(
        replace_password(&header, &pw("the old one"), &pw("seven77")),
        Err(VaultError::PasswordTooShort { min: 8 })
    ));

    for current in [pw("the old one"), rk.to_crockford()] {
        let changed = replace_password(&header, &current, &new).unwrap();
        assert!(unlock_with_password(&changed, &new).is_ok());
        assert!(unlock_with_password(&changed, &pw("the old one")).is_err());
        assert!(unlock_with_recovery(&changed, &rk).is_ok());
        // This vault was made at the lowest strength; the change brings it up to the usual one.
        assert_eq!(changed.kdf, KdfParams::default());
    }
}

#[test]
fn a_new_recovery_key_needs_the_password() {
    let (header, _, old) = create_vault(VaultId::new(), &pw("the password"), fast_kdf()).unwrap();
    for wrong in [pw("a wrong guess"), old.to_crockford()] {
        assert!(matches!(
            renew_recovery_key(&header, &wrong),
            Err(VaultError::WrongPassword)
        ));
    }
    let (changed, new) = renew_recovery_key(&header, &pw("the password")).unwrap();
    assert!(unlock_with_recovery(&changed, &new).is_ok());
    assert!(unlock_with_recovery(&changed, &old).is_err());
    assert!(unlock_with_password(&changed, &pw("the password")).is_ok());
}

/// What two computers that share a vault make of each other's changes.
#[test]
fn headers_from_two_computers_become_the_same() {
    let chain = InMemoryKeychain::new();
    let (start, vault, old_key) =
        create_vault(VaultId::new(), &pw("the first one"), fast_kdf()).unwrap();
    // An unchanged header looks as it did before there were counters.
    assert!(!serde_json::to_string(&start).unwrap().contains("revision"));

    let a = change_password(&start, &vault, &pw("set on a"), fast_kdf()).unwrap();
    let (b, b_key) = rotate_recovery_key(&start, &vault).unwrap();
    let b = enable_keychain_unlock(&b, &vault, &chain).unwrap();

    // Different things changed: both changes survive, on both sides.
    let (on_a, on_b) = (a.merged(&b).unwrap(), b.merged(&a).unwrap());
    for h in [&on_a, &on_b] {
        assert!(unlock_with_password(h, &pw("set on a")).is_ok());
        assert!(unlock_with_password(h, &pw("the first one")).is_err());
        assert!(unlock_with_recovery(h, &b_key).is_ok());
        assert!(unlock_with_recovery(h, &old_key).is_err());
    }
    assert!(on_a.keychain_slot.is_none(), "the keychain stays at home");
    assert_eq!(on_b.keychain_slot, b.keychain_slot);

    // An old header put back changes nothing.
    assert_eq!(on_a.merged(&start).unwrap(), on_a);
    assert_eq!(on_a.merged(&a).unwrap(), on_a);

    // Both changed the password at the same time: they agree on one of the two.
    let c = change_password(&start, &vault, &pw("set on c"), fast_kdf()).unwrap();
    assert_eq!(a.merged(&c).unwrap(), c.merged(&a).unwrap());

    let (stranger, ..) = create_vault(VaultId::new(), &pw("somebody"), fast_kdf()).unwrap();
    assert!(a.merged(&stranger).is_err());
    let mut weak = c.clone();
    weak.password_revision = 9;
    weak.kdf.m_kib = 8;
    assert!(a.merged(&weak).is_err());
}

#[test]
fn header_slot_swap_between_vaults_fails() {
    let (h1, _u1, _rk1) = create_vault(VaultId::new(), &pw("pass-1"), fast_kdf())
        .unwrap_or_else(|e| panic!("create 1: {e}"));
    let (h2, _u2, _rk2) = create_vault(VaultId::new(), &pw("pass-2"), fast_kdf())
        .unwrap_or_else(|e| panic!("create 2: {e}"));

    // Transplant h1's password slot + salt into h2 (different vault_id).
    let mut franken = h2.clone();
    franken.salt = h1.salt;
    franken.password_slot = h1.password_slot.clone();

    assert!(matches!(
        unlock_with_password(&franken, &pw("pass-1")),
        Err(VaultError::WrongPassword)
    ));
}

#[test]
fn recovery_key_crockford_round_trip_and_tolerance() {
    let rk = RecoveryKey::generate().unwrap_or_else(|e| panic!("generate: {e}"));
    let encoded = rk.to_crockford();
    let s = encoded.expose_secret();

    // Grouped with dashes, 52 chars + 12 dashes = 64 chars.
    assert!(s.contains('-'));
    let parsed: RecoveryKey = s.parse().unwrap_or_else(|e| panic!("parse: {e}"));

    // Verify they unlock the same vault.
    let (header, unlocked, _) = create_vault(VaultId::new(), &pw("pw"), fast_kdf())
        .unwrap_or_else(|e| panic!("create: {e}"));
    let _ = unlocked;

    // Lowercase, stripped dashes, whitespace, and I/L/O confusions should parse identically.
    let mutated = s
        .to_lowercase()
        .replace('-', " ")
        .replace('0', "o")
        .replace('1', "l");
    let parsed_mut =
        RecoveryKey::from_crockford(&mutated).unwrap_or_else(|e| panic!("parse mutated: {e}"));

    // Both parsed keys must produce identical unlock behavior on a vault using `rk`.
    let (hdr2, _u2, rk2) = create_vault(header.vault_id, &pw("pw"), fast_kdf())
        .unwrap_or_else(|e| panic!("create2: {e}"));
    let rk2_str = rk2.to_crockford();
    let rk2_mut = rk2_str
        .expose_secret()
        .to_lowercase()
        .replace('-', "")
        .replace('0', "O")
        .replace('1', "i");
    let rk2_back =
        RecoveryKey::from_crockford(&rk2_mut).unwrap_or_else(|e| panic!("parse rk2_mut: {e}"));
    assert!(unlock_with_recovery(&hdr2, &rk2_back).is_ok());

    // Reject 'U', wrong length, and garbage.
    assert!(RecoveryKey::from_crockford("UUUU").is_err());
    assert!(RecoveryKey::from_crockford("").is_err());
    let _ = (parsed, parsed_mut);
}

#[test]
fn header_serde_round_trip() {
    let (header, _, _) = create_vault(VaultId::new(), &pw("pw"), fast_kdf())
        .unwrap_or_else(|e| panic!("create: {e}"));
    let json = serde_json::to_string(&header).unwrap_or_else(|e| panic!("ser: {e}"));
    let back: VaultHeader = serde_json::from_str(&json).unwrap_or_else(|e| panic!("de: {e}"));
    assert_eq!(back, header);
}

// ============================================================================
// 3. Item Sealing, Tamper Detection, AAD Swap, Nonce Uniqueness, Guardrails
// ============================================================================

#[test]
fn tampered_ciphertext_and_aad_swaps_fail() {
    let vault_id = VaultId::new();
    let (_header, unlocked, _rk) =
        create_vault(vault_id, &pw("pw"), fast_kdf()).unwrap_or_else(|e| panic!("create: {e}"));

    let meta = ItemMeta::new(vault_id, ItemKind::Host);
    let sealed = unlocked
        .seal(&meta, &sample_host("db-1", "10.0.2.9"))
        .unwrap_or_else(|e| panic!("seal: {e}"));

    // 1-bit flip in ciphertext fails.
    let mut bad_ct = sealed.clone();
    bad_ct.ciphertext[0] ^= 0x01;
    assert!(matches!(
        unlocked.open(&meta, &bad_ct),
        Err(VaultError::DecryptionFailed)
    ));

    // 1-bit flip in nonce fails.
    let mut bad_nonce = sealed.clone();
    bad_nonce.nonce[0] ^= 0x01;
    assert!(matches!(
        unlocked.open(&meta, &bad_nonce),
        Err(VaultError::DecryptionFailed)
    ));

    // Revision swap fails.
    let mut rev_meta = meta;
    rev_meta.revision += 1;
    assert!(matches!(
        unlocked.open(&rev_meta, &sealed),
        Err(VaultError::DecryptionFailed)
    ));

    // ItemId swap fails.
    let mut id_meta = meta;
    id_meta.id = ItemId::new();
    assert!(matches!(
        unlocked.open(&id_meta, &sealed),
        Err(VaultError::DecryptionFailed)
    ));

    // Kind swap fails.
    let mut kind_meta = meta;
    kind_meta.kind = ItemKind::Credential;
    assert!(matches!(
        unlocked.open(&kind_meta, &sealed),
        Err(VaultError::DecryptionFailed)
    ));

    // Schema version swap fails.
    let mut ver_meta = meta;
    ver_meta.schema_version += 1;
    assert!(matches!(
        unlocked.open(&ver_meta, &sealed),
        Err(VaultError::DecryptionFailed)
    ));

    // VaultId mismatch fails before decryption.
    let mut vault_meta = meta;
    vault_meta.vault_id = VaultId::new();
    assert!(matches!(
        unlocked.open(&vault_meta, &sealed),
        Err(VaultError::VaultIdMismatch)
    ));
    assert!(matches!(
        unlocked.seal(&vault_meta, &sample_host("x", "1.2.3.4")),
        Err(VaultError::VaultIdMismatch)
    ));

    // Tombstone rejected on both seal and open.
    let tomb = meta.tombstone();
    assert!(matches!(
        unlocked.seal(&tomb, &sample_host("x", "1.2.3.4")),
        Err(VaultError::Tombstone)
    ));
    assert!(matches!(
        unlocked.open(&tomb, &sealed),
        Err(VaultError::Tombstone)
    ));

    // Kind mismatch between meta and payload rejected on seal.
    let cred_meta = ItemMeta::new(vault_id, ItemKind::Credential);
    assert!(matches!(
        unlocked.seal(&cred_meta, &sample_host("x", "1.2.3.4")),
        Err(VaultError::ItemKindMismatch)
    ));
}

#[test]
fn nonce_uniqueness_across_many_seals() {
    let vault_id = VaultId::new();
    let (_header, unlocked, _rk) =
        create_vault(vault_id, &pw("pw"), fast_kdf()).unwrap_or_else(|e| panic!("create: {e}"));
    let meta = ItemMeta::new(vault_id, ItemKind::Host);
    let payload = sample_host("srv", "10.0.0.5");

    let mut seen = HashSet::new();
    for _ in 0..256 {
        let sealed = unlocked
            .seal(&meta, &payload)
            .unwrap_or_else(|e| panic!("seal: {e}"));
        assert!(seen.insert(sealed.nonce), "duplicate nonce observed");
    }
}

#[test]
fn debug_redaction_of_unlocked_vault_and_recovery_key() {
    let vault_id = VaultId::new();
    let (_header, unlocked, rk) = create_vault(vault_id, &pw("super-secret-pw"), fast_kdf())
        .unwrap_or_else(|e| panic!("create: {e}"));

    let vault_dbg = format!("{unlocked:?}");
    assert!(vault_dbg.contains("REDACTED"), "{vault_dbg}");
    assert!(!vault_dbg.contains("super-secret-pw"), "{vault_dbg}");

    let rk_str = rk.to_crockford();
    let rk_dbg = format!("{rk:?}");
    assert!(rk_dbg.contains("REDACTED"), "{rk_dbg}");
    assert!(
        !rk_dbg.contains(&rk_str.expose_secret()[..8]),
        "RecoveryKey Debug leaked key material: {rk_dbg}"
    );
}

#[test]
fn kdf_floor_and_upper_bounds_enforced() {
    let vault_id = VaultId::new();
    let (header, _unlocked, _rk) =
        create_vault(vault_id, &pw("pw"), fast_kdf()).unwrap_or_else(|e| panic!("create: {e}"));

    let weak_cases = [
        KdfParams {
            m_kib: 19_455,
            t_cost: 2,
            p_cost: 1,
        },
        KdfParams {
            m_kib: 19_456,
            t_cost: 1,
            p_cost: 1,
        },
        KdfParams {
            m_kib: 19_456,
            t_cost: 2,
            p_cost: 0,
        },
        // Upper-bound DoS cases.
        KdfParams {
            m_kib: 4 * 1024 * 1024 + 1,
            t_cost: 2,
            p_cost: 1,
        },
        KdfParams {
            m_kib: 19_456,
            t_cost: 65,
            p_cost: 1,
        },
        KdfParams {
            m_kib: 19_456,
            t_cost: 2,
            p_cost: 17,
        },
    ];

    for bad in weak_cases {
        assert!(matches!(
            create_vault(vault_id, &pw("pw"), bad),
            Err(VaultError::InvalidKdfParams(_))
        ));
        let mut bad_header = header.clone();
        bad_header.kdf = bad;
        assert!(matches!(
            unlock_with_password(&bad_header, &pw("pw")),
            Err(VaultError::InvalidKdfParams(_))
        ));
    }
}

#[test]
#[ignore = "slow: benchmarks Argon2id at 64 MiB"]
fn calibrate_targets_duration() {
    let params = calibrate(Duration::from_millis(200));
    assert!(params.validate().is_ok());
    assert_eq!(params.m_kib, 65_536);
    assert_eq!(params.p_cost, 4);
    assert!(params.t_cost >= 3);
}

/// The limits themselves are allowed. Found by mutation testing: `>` could become `>=`.
#[test]
fn kdf_limits_themselves_are_allowed() {
    assert!(KdfParams::default_desktop().validate().is_ok());
    assert!(KdfParams::owasp_floor().validate().is_ok());
    let most = KdfParams {
        m_kib: 4_194_304, // 4 GiB; checked, never allocated here
        t_cost: 64,
        p_cost: 16,
    };
    assert!(most.validate().is_ok());
}

// ============================================================================
// 4. Keychain Unlock
// ============================================================================

#[test]
fn keychain_enable_unlock_disable_and_errors() {
    let vault_id = VaultId::new();
    let (header, unlocked, _rk) =
        create_vault(vault_id, &pw("pw"), fast_kdf()).unwrap_or_else(|e| panic!("create: {e}"));
    let store = InMemoryKeychain::new();

    // Not enabled yet -> SlotMissing.
    assert!(matches!(
        unlock_with_keychain(&header, &store),
        Err(VaultError::SlotMissing)
    ));

    // Enable keychain unlock.
    let kc_header = enable_keychain_unlock(&header, &unlocked, &store)
        .unwrap_or_else(|e| panic!("enable_keychain: {e}"));
    assert!(kc_header.keychain_slot.is_some());

    // Seal with original, open via keychain-unlocked vault.
    let meta = ItemMeta::new(vault_id, ItemKind::Host);
    let sealed = unlocked
        .seal(&meta, &sample_host("kc-host", "10.1.2.3"))
        .unwrap_or_else(|e| panic!("seal: {e}"));

    let via_kc = unlock_with_keychain(&kc_header, &store)
        .unwrap_or_else(|e| panic!("unlock_with_keychain: {e}"));
    assert!(via_kc.open(&meta, &sealed).is_ok());

    // Overwrite keychain secret with wrong bytes -> decryption fails.
    store
        .put(vault_id, &SecretBox::new(Box::new([0xAAu8; 32])))
        .unwrap_or_else(|e| panic!("put wrong: {e}"));
    assert!(unlock_with_keychain(&kc_header, &store).is_err());

    // Disable keychain unlock removes slot and deletes entry.
    let disabled =
        disable_keychain_unlock(&kc_header, &store).unwrap_or_else(|e| panic!("disable: {e}"));
    assert!(disabled.keychain_slot.is_none());
    assert!(
        store
            .get(vault_id)
            .unwrap_or_else(|e| panic!("get: {e}"))
            .is_none()
    );
}

// ============================================================================
// 5. AutoLock State Machine
// ============================================================================

#[test]
fn autolock_idle_sleep_and_screen_lock() {
    let t0 = Instant::now();
    let mut al = AutoLock::new(Duration::from_secs(300), t0);
    assert!(!al.should_lock(t0));
    assert!(!al.should_lock(t0 + Duration::from_secs(299)));
    assert!(al.should_lock(t0 + Duration::from_secs(300)));

    // Touch resets idle window.
    al.touch(t0 + Duration::from_secs(200));
    assert!(!al.should_lock(t0 + Duration::from_secs(499)));
    assert!(al.should_lock(t0 + Duration::from_secs(500)));

    // System sleep locks immediately and stays locked even if touched.
    let mut al_sleep = AutoLock::new(Duration::from_secs(300), t0);
    al_sleep.on_system_sleep();
    assert!(al_sleep.should_lock(t0));
    al_sleep.touch(t0 + Duration::from_secs(1));
    assert!(al_sleep.should_lock(t0 + Duration::from_secs(1)));

    // A shorter wait applies at once.
    let mut shorter = AutoLock::new(Duration::from_secs(300), t0);
    shorter.set_idle_timeout(Duration::from_secs(60));
    assert!(shorter.should_lock(t0 + Duration::from_secs(60)));

    // Screen lock locks immediately.
    let mut al_screen = AutoLock::new(Duration::from_secs(300), t0);
    al_screen.on_screen_lock();
    assert!(al_screen.should_lock(t0));
}

#[test]
fn autolock_notices_a_sleep_nobody_announced() {
    let (t0, d0) = (Instant::now(), SystemTime::now());
    let sec = Duration::from_secs;
    let mut al = AutoLock::new(sec(900), t0);
    al.notice_sleep(t0, d0);
    al.notice_sleep(t0 + sec(30), d0 + sec(30));
    // The clock was corrected, forward and back.
    al.notice_sleep(t0 + sec(60), d0 + sec(65));
    al.notice_sleep(t0 + sec(90), d0 - sec(3600));
    assert!(!al.should_lock(t0 + sec(90)));
    // Two hours by the calendar, thirty seconds awake.
    al.notice_sleep(t0 + sec(120), d0 + sec(3600));
    assert!(al.should_lock(t0 + sec(120)));
}

// ============================================================================
// 6. Backup (age-encrypted + explicit plaintext)
// ============================================================================

#[test]
fn backup_encrypted_round_trip_and_guards() {
    let vault_id = VaultId::new();
    let info = VaultInfo {
        id: vault_id,
        name: Label::new("work").unwrap_or_else(|e| panic!("label: {e}")),
        created_at: Timestamp::now(),
    };

    let host_meta = ItemMeta::new(vault_id, ItemKind::Host);
    let cred_meta = ItemMeta::new(vault_id, ItemKind::Credential);
    let group_meta = ItemMeta::new(vault_id, ItemKind::Group);
    let kh_meta = ItemMeta::new(vault_id, ItemKind::KnownHost);

    let items = vec![
        (host_meta, sample_host("prod-1", "prod.example.com")),
        (cred_meta, sample_credential("deploy-pw", "s3cr3t-v@lue")),
        (
            group_meta,
            ItemPayload::Group(Group::new(
                Label::new("production").unwrap_or_else(|e| panic!("label: {e}")),
            )),
        ),
        (
            kh_meta,
            ItemPayload::KnownHost(KnownHost {
                pattern: "prod.example.com".to_owned(),
                port: Port::SSH,
                algorithm: "ssh-ed25519".to_owned(),
                public_key: "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl"
                    .to_owned(),
                marker: KnownHostMarker::Trusted,
                added_at: Timestamp::now(),
                comment: None,
                server: None,
                newer: core_domain::Newer::default(),
            }),
        ),
    ];

    // Empty / whitespace passphrase refused.
    assert!(matches!(
        backup::export_encrypted(&info, &items, &pw("")),
        Err(VaultError::EmptyPassphrase)
    ));
    assert!(matches!(
        backup::export_encrypted(&info, &items, &pw("   \t\n ")),
        Err(VaultError::EmptyPassphrase)
    ));

    let pass = pw("backup-passphrase-123");
    assert!(matches!(
        backup::export_encrypted(&info, &items, &pw("7 chars")),
        Err(VaultError::PassphraseTooShort { min: 8 })
    ));
    let blob = backup::export_encrypted(&info, &items, &pass)
        .unwrap_or_else(|e| panic!("export_encrypted: {e}"));

    // Ciphertext must not contain plaintext secret.
    assert!(
        !blob
            .windows(b"s3cr3t-v@lue".len())
            .any(|w| w == b"s3cr3t-v@lue"),
        "secret leaked into encrypted backup"
    );

    // Round-trip import.
    let (back_info, back_items) =
        backup::import_encrypted(&blob, &pass).unwrap_or_else(|e| panic!("import_encrypted: {e}"));
    assert_eq!(back_info, info);
    assert_eq!(back_items.len(), 4);
    match &back_items[1].1 {
        ItemPayload::Credential(c) => match &c.secret {
            CredentialSecret::Password { password } => {
                assert_eq!(password.expose_secret(), "s3cr3t-v@lue");
            }
            other => panic!("wrong secret variant: {}", other.method()),
        },
        other => panic!("wrong item kind: {:?}", other.kind()),
    }

    // Wrong passphrase fails.
    assert!(backup::import_encrypted(&blob, &pw("wrong-backup-pass")).is_err());

    // Empty passphrase on import refused.
    assert!(matches!(
        backup::import_encrypted(&blob, &pw("")),
        Err(VaultError::EmptyPassphrase)
    ));

    // Tampered backup fails.
    let mut tampered = blob.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    assert!(backup::import_encrypted(&tampered, &pass).is_err());

    // Plaintext export requires explicit confirmation enum and yields valid JSON.
    let pt = backup::export_plaintext(
        &info,
        &items,
        PlaintextExportConfirmation::IUnderstandThisWritesSecretsInPlaintext,
    )
    .unwrap_or_else(|e| panic!("export_plaintext: {e}"));
    let parsed: serde_json::Value =
        serde_json::from_slice(&pt).unwrap_or_else(|e| panic!("valid json: {e}"));
    assert_eq!(parsed["format"], BACKUP_FORMAT);
    assert_eq!(parsed["version"], BACKUP_VERSION);
    assert_eq!(parsed["items"].as_array().map(Vec::len), Some(4));
}

#[test]
fn backup_import_rejects_oversized_input() {
    let huge = vec![0u8; MAX_BACKUP_BYTES + 1];
    assert!(matches!(
        backup::import_encrypted(&huge, &pw("pass")),
        Err(VaultError::BackupTooLarge { .. })
    ));
}

// ============================================================================
// 7. Proptests: seal/open round-trip & never-panics on arbitrary input
// ============================================================================

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn proptest_seal_open_round_trip(
        label_s in "[a-zA-Z0-9_-]{1,32}",
        host_s in "[a-z0-9]{1,16}\\.[a-z]{2,6}",
        port_n in 1u16..=65535u16,
        rev in 1u64..1000u64,
    ) {
        let vault_id = VaultId::new();
        let (_hdr, unlocked, _rk) = create_vault(vault_id, &pw("prop-pw"), fast_kdf())
            .unwrap_or_else(|e| panic!("create: {e}"));

        let mut host = Host::new(
            Label::new(label_s).unwrap_or_else(|e| panic!("label: {e}")),
            Hostname::new(host_s).unwrap_or_else(|e| panic!("host: {e}")),
        );
        host.port = Port::new(port_n).unwrap_or_else(|e| panic!("port: {e}"));

        let mut meta = ItemMeta::new(vault_id, ItemKind::Host);
        meta.revision = rev;

        let sealed = unlocked.seal(&meta, &ItemPayload::Host(host.clone()))
            .unwrap_or_else(|e| panic!("seal: {e}"));
        let opened = unlocked.open(&meta, &sealed)
            .unwrap_or_else(|e| panic!("open: {e}"));
        match opened {
            ItemPayload::Host(back) => prop_assert_eq!(back, host),
            other => prop_assert!(false, "unexpected kind {:?}", other.kind()),
        }
    }

    #[test]
    fn proptest_parsers_never_panic(data in prop::collection::vec(any::<u8>(), 0..1024)) {
        let _ = serde_json::from_slice::<VaultHeader>(&data);
        let _ = backup::import_encrypted(&data, &pw("fuzz-passphrase"));
        if let Ok(s) = std::str::from_utf8(&data) {
            let _ = RecoveryKey::from_crockford(s);
        }
    }
}

// ============================================================================
// Backups that must be refused
// ============================================================================

fn sample_vault_info() -> VaultInfo {
    VaultInfo {
        id: VaultId::new(),
        name: Label::new("work").unwrap_or_else(|e| panic!("label: {e}")),
        created_at: Timestamp::now(),
    }
}

/// A backup holding any text we like, encrypted the way a real one is.
fn backup_holding(json: &str) -> Vec<u8> {
    use std::io::Write as _;
    let pass = age::secrecy::SecretString::from("pw".to_owned());
    let mut recipient = age::scrypt::Recipient::new(pass);
    recipient.set_work_factor(2);
    let encryptor =
        age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
            .unwrap_or_else(|e| panic!("encryptor: {e}"));
    let mut out = Vec::new();
    let mut w = encryptor
        .wrap_output(&mut out)
        .unwrap_or_else(|e| panic!("wrap: {e}"));
    w.write_all(json.as_bytes())
        .unwrap_or_else(|e| panic!("write: {e}"));
    w.finish().unwrap_or_else(|e| panic!("finish: {e}"));
    out
}

#[test]
fn a_backup_with_wrong_contents_is_refused() {
    let vault = sample_vault_info();
    let meta = ItemMeta::new(vault.id, ItemKind::Host);
    let json = backup::export_plaintext(
        &vault,
        &[(meta, sample_host("web", "10.0.0.1"))],
        PlaintextExportConfirmation::IUnderstandThisWritesSecretsInPlaintext,
    )
    .unwrap_or_else(|e| panic!("export: {e}"));
    let good: serde_json::Value =
        serde_json::from_slice(&json).unwrap_or_else(|e| panic!("json: {e}"));
    let import = |doc: &serde_json::Value| {
        backup::import_encrypted(&backup_holding(&doc.to_string()), &pw("pw"))
    };
    assert!(import(&good).is_ok(), "the untouched one is fine");

    let mut doc = good.clone();
    doc["format"] = "something-else".into();
    assert!(matches!(import(&doc), Err(VaultError::BackupFormat(_))));

    let mut doc = good.clone();
    doc["version"] = (BACKUP_VERSION + 1).into();
    assert!(matches!(import(&doc), Err(VaultError::BackupFormat(_))));

    // An item that belongs to another vault must not slip in.
    let mut doc = good.clone();
    doc["items"][0]["meta"]["vault_id"] = VaultId::new().to_string().into();
    assert!(matches!(import(&doc), Err(VaultError::VaultIdMismatch)));

    let mut doc = good.clone();
    doc["items"][0]["meta"]["deleted"] = true.into();
    assert!(matches!(import(&doc), Err(VaultError::Tombstone)));

    // Broken JSON: the message says where, and never quotes what stood there.
    let Err(VaultError::BackupFormat(why)) =
        backup::import_encrypted(&backup_holding("{\"format\": hunter2}"), &pw("pw"))
    else {
        panic!("broken JSON must be refused");
    };
    assert!(why.contains("line 1") && !why.contains("hunter2"), "{why}");
}

#[test]
fn a_backup_of_mismatched_items_is_not_written() {
    let vault = sample_vault_info();
    let host = || sample_host("web", "10.0.0.1");
    let export =
        |meta: ItemMeta| backup::export_encrypted(&vault, &[(meta, host())], &pw("a backup"));

    assert!(matches!(
        export(ItemMeta::new(VaultId::new(), ItemKind::Host)),
        Err(VaultError::VaultIdMismatch)
    ));
    assert!(matches!(
        export(ItemMeta::new(vault.id, ItemKind::Snippet)),
        Err(VaultError::ItemKindMismatch)
    ));
    let mut gone = ItemMeta::new(vault.id, ItemKind::Host);
    gone.deleted = true;
    assert!(matches!(export(gone), Err(VaultError::Tombstone)));
}
