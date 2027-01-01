#![allow(clippy::unwrap_used)]

#[cfg(unix)]
use core_domain::Snippet;
use core_domain::{
    Credential, CredentialSecret, Environment, Group, Host, Hostname, ItemKind, ItemMeta,
    ItemPayload, KnownHost, KnownHostMarker, Label, Port, Tag, Timestamp, Username, VaultId,
    VaultInfo,
};
#[cfg(unix)]
use core_store::SyncChanges;
use core_store::{CURRENT_SCHEMA_VERSION, StoreError, VaultIndex, VaultStore};
use core_vault::{KdfParams, change_password, create_vault, unlock_with_password};
use secrecy::SecretString;
use tempfile::tempdir;

fn test_pw(s: &str) -> SecretString {
    SecretString::from(s.to_owned())
}

#[test]
fn migration_from_empty_db_is_idempotent() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("vault.db");

    {
        let store = VaultStore::open(&db_path).unwrap();
        assert_eq!(store.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
        assert!(store.list_vaults().unwrap().is_empty());
    }
    // Re-open existing DB
    let store = VaultStore::open(&db_path).unwrap();
    assert_eq!(store.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
}

#[test]
fn crud_tombstones_header_update_and_index_search() {
    let store = VaultStore::open_in_memory().unwrap();
    let vault_id = VaultId::new();
    let info = VaultInfo {
        id: vault_id,
        name: Label::new("Work").unwrap(),
        created_at: Timestamp::now(),
    };
    let (header, unlocked, _rk) =
        create_vault(vault_id, &test_pw("master-pw-1"), KdfParams::owasp_floor()).unwrap();
    store.create_vault(&info, &header).unwrap();

    let vaults = store.list_vaults().unwrap();
    assert_eq!(vaults.len(), 1);
    assert_eq!(vaults[0].name.as_str(), "Work");

    // Put host, credential, group, known_host
    let g_meta = ItemMeta::new(vault_id, ItemKind::Group);
    let group = Group::new(Label::new("Production").unwrap());
    store
        .put_item(&unlocked, &g_meta, &ItemPayload::Group(group))
        .unwrap();

    let c_meta = ItemMeta::new(vault_id, ItemKind::Credential);
    let cred = Credential {
        label: Label::new("deploy-pw").unwrap(),
        username: Some(Username::new("deploy").unwrap()),
        secret: CredentialSecret::Password {
            password: test_pw("s3cr3t-pass"),
        },
        replaces: None,
        newer: core_domain::Newer::default(),
    };
    store
        .put_item(&unlocked, &c_meta, &ItemPayload::Credential(cred))
        .unwrap();

    let mut h_meta = ItemMeta::new(vault_id, ItemKind::Host);
    let mut host = Host::new(
        Label::new("prod-api-1").unwrap(),
        Hostname::new("10.0.1.5").unwrap(),
    );
    host.port = Port::new(2222).unwrap();
    host.username = Some(Username::new("deploy").unwrap());
    host.group = Some(g_meta.id);
    host.credential = Some(c_meta.id);
    host.environment = Environment::Prod;
    host.tags.insert(Tag::new("payments").unwrap());
    host.notes = Some("primary rack".into());
    store
        .put_item(&unlocked, &h_meta, &ItemPayload::Host(host.clone()))
        .unwrap();

    let kh_meta = ItemMeta::new(vault_id, ItemKind::KnownHost);
    let kh = KnownHost {
        pattern: "10.0.1.5".into(),
        port: Port::new(2222).unwrap(),
        algorithm: "ssh-ed25519".into(),
        public_key: "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl".into(),
        marker: KnownHostMarker::Trusted,
        added_at: Timestamp::now(),
        comment: None,
        server: None,
        newer: core_domain::Newer::default(),
    };
    store
        .put_item(&unlocked, &kh_meta, &ItemPayload::KnownHost(kh))
        .unwrap();

    // Update host (revision 2)
    h_meta = h_meta.bumped();
    host.label = Label::new("prod-api-primary").unwrap();
    store
        .put_item(&unlocked, &h_meta, &ItemPayload::Host(host))
        .unwrap();

    // Load into VaultIndex and search
    let items = store.list_items(&unlocked).unwrap();
    assert_eq!(items.len(), 4);
    let idx = VaultIndex::from_items(items);
    assert_eq!(idx.search_hosts("payments").len(), 1);
    assert_eq!(idx.search_hosts("10.0.1.5").len(), 1);
    assert_eq!(idx.search_hosts("primary").len(), 1);
    assert_eq!(idx.search_hosts("nonexistent").len(), 0);
    assert!(idx.credential(c_meta.id).is_some());
    assert_eq!(idx.known_hosts().count(), 1);

    // Tombstone delete
    let tomb = store.delete_item(vault_id, &h_meta).unwrap();
    assert!(tomb.deleted);
    assert_eq!(tomb.revision, 3);
    assert!(store.get_item(&unlocked, h_meta.id).unwrap().is_none());
    let tombs = store.list_tombstones(vault_id).unwrap();
    assert_eq!(tombs.len(), 1);
    assert_eq!(tombs[0].id, h_meta.id);

    // Change master password and update header in store
    let new_header = change_password(
        &header,
        &unlocked,
        &test_pw("master-pw-2"),
        KdfParams::owasp_floor(),
    )
    .unwrap();
    store.update_header(&new_header).unwrap();
    let (_info, fetched_header) = store.get_vault(vault_id).unwrap();
    let relocked = unlock_with_password(&fetched_header, &test_pw("master-pw-2")).unwrap();
    assert_eq!(store.list_items(&relocked).unwrap().len(), 3);
}

#[test]
fn no_plaintext_secrets_or_hostnames_in_sqlite_file() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("encrypted.db");

    let secret_hostname = "ultra-secret-host-9941.internal";
    let secret_user = "classified-deploy-user-8821";
    let secret_password = "TOP-SECRET-PASSWORD-77123456";
    let secret_key = "-----BEGIN OPENSSH PRIVATE KEY-----SUPERSECRETKEYBODY9999";

    {
        let store = VaultStore::open(&db_path).unwrap();
        let vault_id = VaultId::new();
        let info = VaultInfo {
            id: vault_id,
            name: Label::new("Vault").unwrap(),
            created_at: Timestamp::now(),
        };
        let (header, unlocked, _rk) =
            create_vault(vault_id, &test_pw("vault-pass"), KdfParams::owasp_floor()).unwrap();
        store.create_vault(&info, &header).unwrap();

        let h_meta = ItemMeta::new(vault_id, ItemKind::Host);
        let mut host = Host::new(
            Label::new("secret-label-5511").unwrap(),
            Hostname::new(secret_hostname).unwrap(),
        );
        host.username = Some(Username::new(secret_user).unwrap());
        store
            .put_item(&unlocked, &h_meta, &ItemPayload::Host(host))
            .unwrap();

        let c1_meta = ItemMeta::new(vault_id, ItemKind::Credential);
        let c1 = Credential {
            label: Label::new("pw-cred").unwrap(),
            username: None,
            secret: CredentialSecret::Password {
                password: test_pw(secret_password),
            },
            replaces: None,
            newer: core_domain::Newer::default(),
        };
        store
            .put_item(&unlocked, &c1_meta, &ItemPayload::Credential(c1))
            .unwrap();

        let c2_meta = ItemMeta::new(vault_id, ItemKind::Credential);
        let c2 = Credential {
            label: Label::new("key-cred").unwrap(),
            username: None,
            secret: CredentialSecret::PrivateKey {
                private_key: test_pw(secret_key),
                passphrase: None,
                certificate: None,
            },
            replaces: None,
            newer: core_domain::Newer::default(),
        };
        store
            .put_item(&unlocked, &c2_meta, &ItemPayload::Credential(c2))
            .unwrap();
    }

    // Scan every file in the tempdir (.db, -wal, -shm) for any plaintext leak
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let path = entry.unwrap().path();
        let raw = std::fs::read(&path).unwrap();
        for needle in [
            secret_hostname,
            secret_user,
            secret_password,
            secret_key,
            "secret-label-5511",
        ] {
            assert!(
                !raw.windows(needle.len()).any(|w| w == needle.as_bytes()),
                "plaintext needle {needle:?} leaked into {}",
                path.display()
            );
        }
    }
}

#[test]
fn rejects_wrong_vault_id() {
    let store = VaultStore::open_in_memory().unwrap();
    let v1 = VaultId::new();
    let v2 = VaultId::new();
    let (h1, u1, _) = create_vault(v1, &test_pw("pw"), KdfParams::owasp_floor()).unwrap();
    store
        .create_vault(
            &VaultInfo {
                id: v1,
                name: Label::new("V1").unwrap(),
                created_at: Timestamp::now(),
            },
            &h1,
        )
        .unwrap();

    let wrong_meta = ItemMeta::new(v2, ItemKind::Group);
    let err = store
        .put_item(
            &u1,
            &wrong_meta,
            &ItemPayload::Group(Group::new(Label::new("G").unwrap())),
        )
        .unwrap_err();
    assert!(matches!(err, StoreError::VaultMismatch));
}

fn vault_in(store: &VaultStore) -> core_vault::UnlockedVault {
    let id = VaultId::new();
    let (header, vault, _) =
        create_vault(id, &test_pw("first password"), KdfParams::owasp_floor()).unwrap();
    let info = VaultInfo {
        id,
        name: Label::new("V").unwrap(),
        created_at: Timestamp::now(),
    };
    store.create_vault(&info, &header).unwrap();
    vault
}

fn host(label: &str) -> ItemPayload {
    ItemPayload::Host(Host::new(
        Label::new(label).unwrap(),
        Hostname::new("h.example").unwrap(),
    ))
}

/// Review R11: the desktop app and `acorn-tui` use the same file.
#[test]
fn two_programs_never_overwrite_each_other() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("vault.db");
    let desktop = VaultStore::open(&path).unwrap();
    let vault = vault_in(&desktop);
    let read = ItemMeta::new(vault.vault_id(), ItemKind::Host);
    desktop.put_item(&vault, &read, &host("web")).unwrap();
    assert!(
        !desktop.changed_elsewhere().unwrap(),
        "own writes don't count"
    );

    let tui = VaultStore::open(&path).unwrap();
    tui.put_item(&vault, &read.bumped(), &host("from the tui"))
        .unwrap();
    assert!(desktop.changed_elsewhere().unwrap());
    assert!(!desktop.changed_elsewhere().unwrap(), "said once");

    let r = desktop.put_item(&vault, &read.bumped(), &host("from the desktop"));
    assert!(matches!(r, Err(StoreError::ItemChangedElsewhere(_))));
    let r = desktop.delete_item(vault.vault_id(), &read);
    assert!(matches!(r, Err(StoreError::ItemChangedElsewhere(_))));
    let (now, payload) = desktop.get_item(&vault, read.id).unwrap().unwrap();
    assert_eq!(
        payload.to_json().unwrap(),
        host("from the tui").to_json().unwrap()
    );

    tui.delete_item(vault.vault_id(), &now).unwrap();
    let r = desktop.put_item(&vault, &now.bumped(), &host("too late"));
    assert!(matches!(r, Err(StoreError::ItemChangedElsewhere(_))));
    desktop.delete_item(vault.vault_id(), &now).unwrap();
}

#[test]
fn a_changed_password_leaves_nothing_of_the_old_one_and_overwrites_no_newer_one() {
    let dir = tempdir().unwrap();
    let store = VaultStore::open(&dir.path().join("vault.db")).unwrap();
    let vault = vault_in(&store);
    let (_, before) = store.get_vault(vault.vault_id()).unwrap();
    let change = |pw| change_password(&before, &vault, &test_pw(pw), KdfParams::owasp_floor());
    let (one, two) = (change("one").unwrap(), change("two").unwrap());
    store.update_header(&one).unwrap();

    let old: String = before
        .password_slot
        .ciphertext
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    for file in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(old.len()).any(|w| w == old.as_bytes()));
    }

    // Both were made from the same header. The second program must not win or lose silently.
    let second = store.update_header(&two);
    let (_, stored) = store.get_vault(vault.vault_id()).unwrap();
    match second {
        Ok(()) => assert_eq!(stored, two),
        Err(e) => {
            assert!(matches!(e, StoreError::HeaderChangedElsewhere));
            assert_eq!(stored, one);
        }
    }
    assert!(matches!(
        store.update_header(&before),
        Err(StoreError::HeaderChangedElsewhere)
    ));
}

#[test]
fn a_backup_is_restored_whole_and_never_over_something_newer() {
    let store = VaultStore::open_in_memory().unwrap();
    let vault = vault_in(&store);
    let id = vault.vault_id();
    let [same, gone, edited, missing] = [(); 4].map(|()| ItemMeta::new(id, ItemKind::Host));
    for (m, label) in [(same, "same"), (gone, "gone"), (edited, "edited")] {
        store.put_item(&vault, &m, &host(label)).unwrap();
    }
    let mut backup = store.list_items(&vault).unwrap();
    backup.push((missing, host("missing")));
    store.delete_item(id, &gone).unwrap();
    store
        .put_item(&vault, &edited.bumped(), &host("newer"))
        .unwrap();

    let labels = || {
        let index = VaultIndex::from_items(store.list_items(&vault).unwrap());
        let mut l: Vec<_> = index.hosts().map(|(_, h)| h.label.to_string()).collect();
        l.sort();
        l
    };
    let before = labels();

    // One that can't be stored: nothing is.
    let mut broken = backup.clone();
    let mut wrong = ItemMeta::new(id, ItemKind::Group);
    wrong.revision = 5;
    broken.push((wrong, host("not a group")));
    assert!(store.restore_items(&vault, &broken).is_err());
    assert_eq!(labels(), before);

    let r = store.restore_items(&vault, &backup).unwrap();
    assert_eq!((r.restored, r.unchanged, r.newer_here), (2, 1, 1));
    let after = ["edited (from backup)", "gone", "missing", "newer", "same"];
    assert_eq!(labels(), after);
    let r = store.restore_items(&vault, &backup).unwrap();
    assert_eq!((r.restored, r.newer_here), (0, 1));
    assert_eq!(labels(), after, "a second time adds nothing");
}

/// A database as version 2 of the schema left it.
#[test]
fn an_existing_vault_still_opens_after_the_schema_change() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("vault.db");
    let id;
    let header;
    {
        let store = VaultStore::open(&path).unwrap();
        let vault = vault_in(&store);
        id = vault.vault_id();
        header = store.get_vault(id).unwrap().1;
        let meta = ItemMeta::new(id, ItemKind::Host);
        store.put_item(&vault, &meta, &host("kept")).unwrap();
        let gone = ItemMeta::new(id, ItemKind::Host);
        store.put_item(&vault, &gone, &host("gone")).unwrap();
        store.delete_item(id, &gone).unwrap();
    }
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute_batch(
        "DROP TABLE item_versions; DROP TABLE sync_devices;
         DELETE FROM schema_migrations WHERE version >= 3;
         CREATE TABLE sync_folders (vault_id BLOB NOT NULL, folder TEXT NOT NULL,
            sequence INTEGER NOT NULL, header_digest BLOB NOT NULL, PRIMARY KEY (vault_id, folder),
            FOREIGN KEY (vault_id) REFERENCES vaults(vault_id) ON DELETE CASCADE);
         CREATE TABLE sync_items (vault_id BLOB NOT NULL, folder TEXT NOT NULL,
            item_id BLOB NOT NULL, digest BLOB NOT NULL, PRIMARY KEY (vault_id, folder, item_id),
            FOREIGN KEY (vault_id, folder) REFERENCES sync_folders(vault_id, folder) ON DELETE CASCADE);
         INSERT INTO sync_folders SELECT vault_id, '/f', 4, x'00' FROM vaults;
         INSERT INTO sync_items SELECT vault_id, '/f', item_id, x'01' FROM items;",
    )
    .unwrap();
    drop(raw);

    let store = VaultStore::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), CURRENT_SCHEMA_VERSION);
    let vault = unlock_with_password(&header, &test_pw("first password")).unwrap();
    assert_eq!(store.list_items(&vault).unwrap().len(), 1);
    assert_eq!(store.list_tombstones(id).unwrap().len(), 1);
    drop(store);

    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("INSERT INTO schema_migrations VALUES (99)", [])
        .unwrap();
    drop(raw);
    assert!(matches!(
        VaultStore::open(&path),
        Err(StoreError::NewerDatabase(99))
    ));
}

/// Review R18: a vault that was half joined blocked the next try.
#[test]
fn joining_that_fails_leaves_no_vault() {
    let store = VaultStore::open_in_memory().unwrap();
    let id = VaultId::new();
    let info = VaultInfo {
        id,
        name: Label::new("Work").unwrap(),
        created_at: Timestamp::now(),
    };
    let (header, _, _) = create_vault(id, &test_pw("pw"), KdfParams::owasp_floor()).unwrap();
    let r: Result<(), StoreError> = store.join_transaction(&info, &header, |here| {
        assert_eq!(here.info.id, id);
        Err(StoreError::CorruptRow("made up"))
    });
    assert!(r.is_err());
    assert!(store.list_vaults().unwrap().is_empty());
    let r: Result<(), StoreError> =
        store.join_transaction(&info, &header, |_| Ok((Default::default(), ())));
    r.unwrap();
    assert_eq!(store.list_vaults().unwrap().len(), 1);

    // A second one would never be opened.
    let second = VaultInfo {
        id: VaultId::new(),
        ..info
    };
    let (header, _, _) = create_vault(second.id, &test_pw("pw"), KdfParams::owasp_floor()).unwrap();
    let r: Result<(), StoreError> =
        store.join_transaction(&second, &header, |_| Ok((Default::default(), ())));
    assert!(matches!(r, Err(StoreError::AlreadyHasVault)));
    assert_eq!(store.list_vaults().unwrap().len(), 1);
}

/// Runs one test of this program with a limit on the size of files, which stands for a full disk.
/// The signal is ignored, so that writing fails instead of ending the program.
#[cfg(unix)]
fn with_full_disk(test: &str, db: &std::path::Path) -> bool {
    std::process::Command::new("sh")
        .args([
            "-c",
            "trap '' XFSZ; ulimit -f 300; exec \"$0\" --exact \"$1\" --nocapture",
        ])
        .arg(std::env::current_exe().unwrap())
        .arg(test)
        .env("ACORN_FULL_DISK", db)
        .status()
        .unwrap()
        .success()
}

/// Review R20: the new recovery key was in force, but an error said that nothing had changed.
#[cfg(unix)]
#[test]
fn what_is_stored_is_never_reported_as_failed() {
    let id = "01890000-0000-7000-8000-000000000001"
        .parse::<VaultId>()
        .unwrap();
    let last_item = |store: &VaultStore| {
        let mut items: Vec<_> = store.list_stored(id).unwrap();
        items.retain(|(m, _)| !m.deleted);
        items.pop().unwrap().0
    };
    if let Some(db) = std::env::var_os("ACORN_FULL_DISK") {
        let store = VaultStore::open(std::path::Path::new(&db)).unwrap();
        let (_, old) = store.get_vault(id).unwrap();
        // Something at the end of the file has to be written too, beyond the limit.
        store.delete_item(id, &last_item(&store)).unwrap();
        let vault = unlock_with_password(&old, &test_pw("password0")).unwrap();
        let floor = KdfParams::owasp_floor();
        let new = change_password(&old, &vault, &test_pw("password1"), floor).unwrap();
        store.update_header(&new).unwrap();
        assert_eq!(store.get_vault(id).unwrap().1, new);

        store.delete_item(id, &last_item(&store)).unwrap();
        let newer = change_password(&new, &vault, &test_pw("password2"), floor).unwrap();
        let taken_over: Result<&str, StoreError> = store.sync_transaction(id, |_| {
            let changes = SyncChanges {
                header: Some(newer.clone()),
                ..SyncChanges::default()
            };
            Ok((changes, "said"))
        });
        assert_eq!(taken_over.unwrap(), "said");
        // Still in the log, or this test proves nothing.
        assert!(
            std::fs::metadata(wal(std::path::Path::new(&db)))
                .unwrap()
                .len()
                > 0
        );
        return;
    }

    let dir = tempdir().unwrap();
    let db = dir.path().join("vault.db");
    let store = VaultStore::open(&db).unwrap();
    let info = VaultInfo {
        id,
        name: Label::new("Work").unwrap(),
        created_at: Timestamp::now(),
    };
    let (header, vault, _) =
        create_vault(id, &test_pw("password0"), KdfParams::owasp_floor()).unwrap();
    store.create_vault(&info, &header).unwrap();
    for _ in 0..40 {
        let meta = ItemMeta::new(id, ItemKind::Snippet);
        let snippet = Snippet::new(Label::new("long").unwrap(), "x".repeat(20_000)).unwrap();
        store
            .put_item(&vault, &meta, &ItemPayload::Snippet(snippet))
            .unwrap();
    }
    drop(store);
    assert!(with_full_disk(
        "what_is_stored_is_never_reported_as_failed",
        &db
    ));

    // The next opening empties the log, which holds the old wrapped keys.
    let store = VaultStore::open(&db).unwrap();
    assert_eq!(std::fs::metadata(wal(&db)).unwrap().len(), 0);
    let (_, header) = store.get_vault(id).unwrap();
    assert!(unlock_with_password(&header, &test_pw("password2")).is_ok());
}

/// Another program that reads holds the log. It is emptied at the next look after that.
#[test]
fn a_log_that_is_in_use_is_emptied_later() {
    let dir = tempdir().unwrap();
    let db = dir.path().join("vault.db");
    let store = VaultStore::open(&db).unwrap();
    let id = VaultId::new();
    let info = VaultInfo {
        id,
        name: Label::new("Work").unwrap(),
        created_at: Timestamp::now(),
    };
    let (old, vault, _) = create_vault(id, &test_pw("pw"), KdfParams::owasp_floor()).unwrap();
    store.create_vault(&info, &old).unwrap();
    let reader = rusqlite::Connection::open(&db).unwrap();
    reader
        .execute_batch("BEGIN; SELECT * FROM vaults;")
        .unwrap();
    let new = change_password(&old, &vault, &test_pw("pw2"), KdfParams::owasp_floor()).unwrap();
    store.update_header(&new).unwrap();
    store.changed_elsewhere().unwrap();
    assert!(std::fs::metadata(wal(&db)).unwrap().len() > 0);
    drop(reader);
    store.changed_elsewhere().unwrap();
    assert_eq!(std::fs::metadata(wal(&db)).unwrap().len(), 0);
}

fn wal(db: &std::path::Path) -> std::path::PathBuf {
    db.with_extension("db-wal")
}
