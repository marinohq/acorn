//! Two computers sync through a real OpenSSH server. Skips when `HARNESS_*` is unset.

#![allow(clippy::unwrap_used)]

use core_domain::{
    Host, Hostname, ItemKind, ItemMeta, ItemPayload, Label, Port, Timestamp, Username, VaultId,
    VaultInfo,
};
use core_sftp::SftpClient;
use core_ssh::{
    AuthMethod, ConnectError, ConnectTarget, Session, SshConfig, TrustSnapshot, connect,
};
use core_store::VaultStore;
use core_sync::{SyncReport, join_contents, merge_folder};
use core_sync_ssh::RemoteFolder;
use core_vault::{KdfParams, UnlockedVault, create_vault};
use secrecy::SecretString;

async fn session() -> Option<Session> {
    let Ok(host) = std::env::var("HARNESS_KEY_HOST") else {
        assert_ne!(std::env::var("HARNESS_REQUIRED").ok().as_deref(), Some("1"));
        eprintln!("SKIPPED: HARNESS_KEY_HOST not set");
        return None;
    };
    let key = std::env::var("HARNESS_KEY").unwrap_or_else(|_| "/harness/id_ed25519".into());
    let key = SecretString::from(std::fs::read_to_string(key).unwrap());
    let mut target = ConnectTarget {
        host: Hostname::new(host).unwrap(),
        port: Port::SSH,
        username: Username::new("tester").unwrap(),
        auth: vec![],
        jump_chain: vec![],
    };
    let config = SshConfig::default();
    let known = match connect(&target, &TrustSnapshot::empty(), &config).await {
        Err(ConnectError::HostKeyRejected(r)) => r
            .into_trusted_known_host(Timestamp::now())
            .unwrap()
            .unwrap(),
        _ => panic!("an unknown key must be asked about"),
    };
    target.auth = vec![AuthMethod::private_key(key, None)];
    let trust = TrustSnapshot::from_vault(vec![known]);
    Some(connect(&target, &trust, &config).await.unwrap())
}

async fn sync(
    folder: &mut RemoteFolder,
    sftp: &SftpClient,
    store: &VaultStore,
    vault: &UnlockedVault,
) -> SyncReport {
    let id = vault.vault_id();
    let contents = folder.read(sftp, id).await.unwrap();
    let out = merge_folder(store, vault, contents, core_sync::Accept::default()).unwrap();
    folder.write(sftp, &out, id).await.unwrap();
    out.finish(store, Ok(())).unwrap()
}

fn add(store: &VaultStore, vault: &UnlockedVault, name: &str) {
    let host = Host::new(
        Label::new(name).unwrap(),
        Hostname::new("h.example").unwrap(),
    );
    let meta = ItemMeta::new(vault.vault_id(), ItemKind::Host);
    store
        .put_item(vault, &meta, &ItemPayload::Host(host))
        .unwrap();
}

fn count(store: &VaultStore, vault: &UnlockedVault) -> usize {
    store.list_items(vault).unwrap().len()
}

#[tokio::test]
async fn two_computers_meet_on_a_server() {
    let Some(session) = session().await else {
        return;
    };
    let sftp = SftpClient::open(&session).await.unwrap();
    let place = format!("sync-test-{}/deeper", uuid::Uuid::now_v7().simple());
    let mut there = RemoteFolder::new(&place).unwrap();
    assert!(there.vaults(&sftp).await.unwrap().is_empty());

    let password = SecretString::from("correct horse battery");
    let id = VaultId::new();
    let (header, vault, _) = create_vault(id, &password, KdfParams::owasp_floor()).unwrap();
    let info = VaultInfo {
        id,
        name: Label::new("Personal").unwrap(),
        created_at: Timestamp::now(),
    };
    let first = VaultStore::open_in_memory().unwrap();
    first.create_vault(&info, &header).unwrap();
    for n in 0..40 {
        add(&first, &vault, &format!("server {n}"));
    }
    assert_eq!(sync(&mut there, &sftp, &first, &vault).await.sent, 40);

    // The second computer has nothing but the server and the master password.
    let mut other = RemoteFolder::new(&place).unwrap();
    let found = other.vaults(&sftp).await.unwrap();
    assert_eq!(found.iter().map(|v| v.id).collect::<Vec<_>>(), [id]);
    let second = VaultStore::open_in_memory().unwrap();
    let contents = other.read(&sftp, id).await.unwrap();
    let wrong = SecretString::from("not the password");
    assert!(join_contents(&second, contents, id, &wrong).is_err());
    let contents = other.read(&sftp, id).await.unwrap();
    let (_, vault2, out) = join_contents(&second, contents, id, &password).unwrap();
    other.write(&sftp, &out, id).await.unwrap();
    assert_eq!(out.finish_join(&second, Ok(())).not_written, None);
    assert_eq!(count(&second, &vault2), 40);

    // Back and forth at once, within the same second, with what was read before still in memory.
    for round in 0..3 {
        add(&first, &vault, &format!("from the first, {round}"));
        sync(&mut there, &sftp, &first, &vault).await;
        assert_eq!(sync(&mut other, &sftp, &second, &vault2).await.received, 1);
        add(&second, &vault2, &format!("from the second, {round}"));
        sync(&mut other, &sftp, &second, &vault2).await;
        assert_eq!(sync(&mut there, &sftp, &first, &vault).await.received, 1);
    }
    assert_eq!(count(&first, &vault), 46);
    assert_eq!(count(&second, &vault2), 46);
    let quiet = sync(&mut there, &sftp, &first, &vault).await;
    assert_eq!((quiet.sent, quiet.received, quiet.ignored_files), (0, 0, 0));

    // The first one's connection ends after the items, before it says that they are there.
    add(&first, &vault, "written, but not said");
    let contents = there.read(&sftp, id).await.unwrap();
    let out = merge_folder(&first, &vault, contents, core_sync::Accept::default()).unwrap();
    let files: Vec<_> = out.files().collect();
    for (name, bytes) in &files[..files.len() - 1] {
        let (sub, file) = name.rsplit_once('/').unwrap();
        let folder = format!("{place}/{id}/{sub}");
        sftp.replace_small(&folder, file, bytes).await.unwrap();
    }
    let mut received = 0;
    for _ in 0..12 {
        received += sync(&mut other, &sftp, &second, &vault2).await.received;
    }
    assert_eq!(received, 1);

    // Nobody else on the server can look in, and no half-written files stay.
    let dir = format!("{place}/{id}");
    for entry in sftp.list_dir(&format!("{dir}/items")).await.unwrap() {
        assert_eq!(entry.permissions & 0o077, 0, "{}", entry.name);
        assert!(entry.name.ends_with(".json"), "{}", entry.name);
    }
    for entry in sftp.list_dir(&place).await.unwrap() {
        assert_eq!(entry.permissions & 0o077, 0, "{}", entry.name);
    }

    // A file that can't be read just now is not missing, at this look or at the next one.
    let items = sftp.list_dir(&format!("{dir}/items")).await.unwrap();
    let closed = &items[1].path;
    let before = sftp.read_small(closed, 1 << 20).await.unwrap();
    let mut anew = RemoteFolder::new(&place).unwrap();
    sftp.chmod(closed, 0o000).await.unwrap();
    for look in 0..3 {
        let report = sync(&mut anew, &sftp, &first, &vault).await;
        assert_eq!((report.sent, report.damaged.len()), (0, 1), "look {look}");
    }
    sftp.chmod(closed, 0o600).await.unwrap();
    assert_eq!(sftp.read_small(closed, 1 << 20).await.unwrap(), before);
    assert!(
        sync(&mut anew, &sftp, &first, &vault)
            .await
            .damaged
            .is_empty()
    );

    // The server damages a file: it is noticed, not used, and written again from here.
    let items = sftp.list_dir(&format!("{dir}/items")).await.unwrap();
    let folder = format!("{dir}/items");
    sftp.replace_small(&folder, &items[0].name, b"{}")
        .await
        .unwrap();
    let mut anew = RemoteFolder::new(&place).unwrap();
    let report = sync(&mut anew, &sftp, &first, &vault).await;
    assert_eq!(report.repaired.len(), 1);
    assert_eq!(count(&first, &vault), 47);
}
