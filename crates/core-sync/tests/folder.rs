//! Folder sync between devices that each have their own database.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use core_domain::*;
use core_store::VaultStore;
use core_sync::{SyncError, SyncReport, join_vault, sync_vault, vaults_in_folder};
use core_vault::{KdfParams, UnlockedVault, change_password, create_vault};
use secrecy::SecretString;

const PASSWORD: &str = "correct horse battery";

struct Device {
    store: VaultStore,
    vault: UnlockedVault,
}

impl Device {
    fn first(folder: &Path) -> Self {
        let store = VaultStore::open_in_memory().unwrap();
        let id = VaultId::new();
        let (header, vault, _) =
            create_vault(id, &SecretString::from(PASSWORD), KdfParams::owasp_floor()).unwrap();
        let info = VaultInfo {
            id,
            name: Label::new("Personal").unwrap(),
            created_at: Timestamp::now(),
        };
        store.create_vault(&info, &header).unwrap();
        let d = Self { store, vault };
        d.sync(folder);
        d
    }

    fn join(folder: &Path) -> Self {
        let store = VaultStore::open_in_memory().unwrap();
        let id = vaults_in_folder(folder).unwrap()[0].id;
        let (_, vault, _) = join_vault(&store, folder, id, &SecretString::from(PASSWORD)).unwrap();
        Self { store, vault }
    }

    fn sync(&self, folder: &Path) -> SyncReport {
        sync_vault(
            &self.store,
            &self.vault,
            folder,
            core_sync::Accept::default(),
        )
        .unwrap()
    }

    fn add(&self, label: &str) -> ItemMeta {
        let meta = ItemMeta::new(self.vault.vault_id(), ItemKind::Host);
        self.write(&meta, label);
        meta
    }

    fn write(&self, meta: &ItemMeta, label: &str) {
        self.store
            .put_item(&self.vault, meta, &host(label))
            .unwrap();
    }

    fn edit(&self, id: ItemId, label: &str) {
        let (meta, _) = self.store.get_item(&self.vault, id).unwrap().unwrap();
        self.write(&meta.bumped(), label);
    }

    fn delete(&self, id: ItemId) {
        let (meta, _) = self.store.get_item(&self.vault, id).unwrap().unwrap();
        self.store
            .delete_item(self.vault.vault_id(), &meta)
            .unwrap();
    }

    fn labels(&self) -> Vec<String> {
        let mut out: Vec<_> = self
            .store
            .list_items(&self.vault)
            .unwrap()
            .into_iter()
            .filter_map(|(_, p)| match p {
                ItemPayload::Host(h) => Some(h.label.to_string()),
                _ => None,
            })
            .collect();
        out.sort();
        out
    }
}

fn host(label: &str) -> ItemPayload {
    ItemPayload::Host(Host::new(
        Label::new(label).unwrap(),
        Hostname::new("host.example").unwrap(),
    ))
}

fn item_file(folder: &Path, d: &Device, id: ItemId) -> PathBuf {
    folder
        .join(d.vault.vault_id().to_string())
        .join("items")
        .join(format!("{id}.json"))
}

#[test]
fn a_second_sync_without_changes_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    a.add("web");
    let first = a.sync(dir.path());
    assert_eq!((first.sent, first.conflicts), (1, 0));
    let again = a.sync(dir.path());
    assert_eq!((again.sent, again.received, again.conflicts), (0, 0, 0));
    assert_eq!(again.sequence, first.sequence);
}

#[test]
fn another_device_joins_with_the_password_and_gets_every_kind_of_item() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    a.add("web");
    let cred = Credential {
        label: Label::new("deploy key").unwrap(),
        username: None,
        secret: CredentialSecret::Password {
            password: SecretString::from("hunter2-secret"),
        },
        replaces: None,
        newer: core_domain::Newer::default(),
    };
    let meta = ItemMeta::new(a.vault.vault_id(), ItemKind::Credential);
    a.store
        .put_item(&a.vault, &meta, &ItemPayload::Credential(cred))
        .unwrap();
    a.sync(dir.path());

    let b = Device::join(dir.path());
    assert_eq!(b.labels(), ["web"]);
    assert!(b.store.get_item(&b.vault, meta.id).unwrap().is_some());

    let written = std::fs::read_to_string(item_file(dir.path(), &a, meta.id)).unwrap();
    assert!(!written.contains("hunter2") && !written.contains("deploy key"));
}

#[test]
fn joining_with_a_wrong_password_keeps_nothing() {
    let dir = tempfile::tempdir().unwrap();
    Device::first(dir.path());
    let store = VaultStore::open_in_memory().unwrap();
    let id = vaults_in_folder(dir.path()).unwrap()[0].id;
    let r = join_vault(
        &store,
        dir.path(),
        id,
        &SecretString::from("wrong password"),
    );
    assert!(matches!(r, Err(SyncError::Vault(_))));
    assert!(store.list_vaults().unwrap().is_empty());
}

#[test]
fn edits_and_deletions_reach_the_other_device() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let web = a.add("web").id;
    let old = a.add("old").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());

    a.edit(web, "web-2");
    a.delete(old);
    a.sync(dir.path());
    let r = b.sync(dir.path());
    assert_eq!((r.received, r.conflicts), (2, 0));
    assert_eq!(b.labels(), ["web-2"]);

    // The deleted one stays deleted on both.
    a.sync(dir.path());
    assert_eq!(a.labels(), ["web-2"]);
}

#[test]
fn edits_on_both_devices_keep_both_versions_even_with_different_revisions() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());

    b.edit(id, "from-b");
    // Two edits on A, so its revision is higher. B's edit must still not vanish.
    a.edit(id, "a-1");
    std::thread::sleep(std::time::Duration::from_millis(5));
    a.edit(id, "from-a");
    a.sync(dir.path());

    assert_eq!(b.sync(dir.path()).conflicts, 1);
    let both = ["from-a", "from-b (other device)"];
    assert_eq!(b.labels(), both);
    assert_eq!(a.sync(dir.path()).conflicts, 0, "settled once, not again");
    assert_eq!(a.labels(), both);
    for d in [&a, &b] {
        let r = d.sync(dir.path());
        assert_eq!((r.sent, r.received), (0, 0));
    }
}

#[test]
fn the_same_edit_on_both_devices_is_not_a_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());
    a.edit(id, "same");
    b.edit(id, "same");
    a.sync(dir.path());
    assert_eq!(b.sync(dir.path()).conflicts, 0);
    assert_eq!(b.labels(), ["same"]);
}

#[test]
fn an_edit_wins_over_a_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());
    b.edit(id, "still needed");
    a.delete(id);
    a.sync(dir.path());
    b.sync(dir.path());
    a.sync(dir.path());
    assert_eq!(a.labels(), ["still needed"]);
    assert_eq!(b.labels(), ["still needed"]);
}

#[test]
fn a_folder_that_went_back_is_refused_until_accepted_and_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let old = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let vault_dir = dir.path().join(a.vault.vault_id().to_string());
    copy_dir(&vault_dir, old.path());
    a.edit(id, "newer");
    a.sync(dir.path());
    std::fs::remove_dir_all(&vault_dir).unwrap();
    copy_dir(old.path(), &vault_dir);

    let r = sync_vault(&a.store, &a.vault, dir.path(), core_sync::Accept::default());
    assert!(matches!(r, Err(SyncError::RollbackDetected { .. })));
    sync_vault(
        &a.store,
        &a.vault,
        dir.path(),
        core_sync::Accept {
            older: true,
            deletions: true,
        },
    )
    .unwrap();
    assert_eq!(a.labels(), ["newer"]);
    assert_eq!(Device::join(dir.path()).labels(), ["newer"]);
}

fn went_back(d: &Device, folder: &Path) -> bool {
    let r = sync_vault(&d.store, &d.vault, folder, core_sync::Accept::default());
    matches!(r, Err(SyncError::RollbackDetected { .. }))
}

fn device_files(folder: &Path, d: &Device) -> Vec<PathBuf> {
    let dir = folder.join(d.vault.vault_id().to_string()).join("devices");
    let files = std::fs::read_dir(dir).unwrap();
    files.map(|e| e.unwrap().path()).collect()
}

/// Whoever carries the files can't sign another number, but could take the file with it away.
#[test]
fn a_folder_that_went_back_cannot_hide_it_by_leaving_out_a_number() {
    let dir = tempfile::tempdir().unwrap();
    let old = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let [number_of_a] = device_files(dir.path(), &a).try_into().unwrap();
    let b = Device::join(dir.path());
    let vault_dir = dir.path().join(a.vault.vault_id().to_string());
    copy_dir(&vault_dir, old.path());
    a.edit(id, "newer");
    a.sync(dir.path());
    b.sync(dir.path());

    std::fs::remove_dir_all(&vault_dir).unwrap();
    copy_dir(old.path(), &vault_dir);
    std::fs::remove_file(&number_of_a).unwrap();
    // Told at every sync, and nothing is lost.
    for _ in 0..2 {
        assert_eq!(missing(&b.sync(dir.path())), 1);
        assert_eq!(b.labels(), ["newer"]);
    }
    std::fs::copy(
        old.path()
            .join("devices")
            .join(number_of_a.file_name().unwrap()),
        &number_of_a,
    )
    .unwrap();
    assert!(went_back(&b, dir.path()));
}

/// News from a third computer is no reason to forget how far the others were.
#[test]
fn an_old_number_is_still_old_after_news_from_somebody_else() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let [number_of_a] = device_files(dir.path(), &a).try_into().unwrap();
    let old = std::fs::read(&number_of_a).unwrap();
    let b = Device::join(dir.path());
    a.edit(id, "newer");
    a.sync(dir.path());
    b.sync(dir.path());

    let c = Device::join(dir.path());
    c.add("from-c");
    c.sync(dir.path());
    std::fs::write(&number_of_a, old).unwrap();
    // The folder is alive, so a single file may lag behind.
    assert_eq!(b.labels(), ["newer"]);
    b.sync(dir.path());
    assert_eq!(b.labels(), ["from-c", "newer"]);
    // But not for ever.
    assert!(went_back(&b, dir.path()));
    a.add("next");
    a.sync(dir.path());
    b.sync(dir.path());
    assert!(has(&b, "next"));
}

fn missing(r: &SyncReport) -> usize {
    r.computers.iter().filter(|c| c.missing).count()
}

/// The others move one after the other, and a slow sync program brings files one by one.
#[test]
fn moving_three_computers_to_a_new_folder_asks_nothing() {
    let one = tempfile::tempdir().unwrap();
    let two = tempfile::tempdir().unwrap();
    let a = Device::first(one.path());
    a.add("web");
    a.sync(one.path());
    let b = Device::join(one.path());
    let c = Device::join(one.path());
    c.add("from-c");
    c.sync(one.path());
    a.sync(one.path());
    b.sync(one.path());

    a.sync(two.path());
    for _ in 0..3 {
        assert_eq!(missing(&b.sync(two.path())), 1, "C hasn't moved yet");
    }
    // Or never will.
    let gone = b.sync(two.path()).missing;
    b.store
        .forget_sync_devices(b.vault.vault_id(), &gone)
        .unwrap();
    assert_eq!(missing(&b.sync(two.path())), 0);
    c.sync(two.path());
    assert_eq!(missing(&b.sync(two.path())), 0);
    assert_eq!(b.labels(), c.labels());

    for file in device_files(two.path(), &a) {
        std::fs::remove_file(file).unwrap();
    }
    b.sync(two.path());
}

#[test]
fn moving_to_an_empty_folder_asks_nothing() {
    let one = tempfile::tempdir().unwrap();
    let two = tempfile::tempdir().unwrap();
    let a = Device::first(one.path());
    a.add("web");
    a.sync(one.path());
    let b = Device::join(one.path());
    a.add("db");
    a.sync(one.path());
    b.sync(one.path());
    for _ in 0..3 {
        b.sync(two.path());
    }
    a.sync(two.path());
    b.sync(two.path());
    assert_eq!(a.labels(), b.labels());
    // The numbers from before still count.
    std::fs::remove_dir_all(two.path().join(a.vault.vault_id().to_string())).unwrap();
    b.sync(two.path());
    let b_dir = one.path().join(a.vault.vault_id().to_string());
    copy_dir(&b_dir, &two.path().join(a.vault.vault_id().to_string()));
    assert!(went_back(&b, two.path()));
}

#[test]
fn only_someone_who_can_open_the_vault_can_write_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let path = item_file(dir.path(), &a, id);
    let good = std::fs::read_to_string(&path).unwrap();

    // A made-up deletion.
    let mut v: serde_json::Value = serde_json::from_str(&good).unwrap();
    v["meta"]["deleted"] = true.into();
    v["meta"]["revision"] = 99.into();
    v["sealed"] = serde_json::Value::Null;
    std::fs::write(&path, v.to_string()).unwrap();
    // Not believed, named, and written again.
    let name = format!("items/{id}.json");
    assert_eq!(a.sync(dir.path()).repaired, [name.as_str()]);
    assert_eq!(a.labels(), ["web"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), good);

    // A made-up number for a device.
    let devices = path.ancestors().nth(2).unwrap().join("devices");
    let device = std::fs::read_dir(devices).unwrap().next().unwrap().unwrap();
    let good = std::fs::read_to_string(device.path()).unwrap();
    let mut m: serde_json::Value = serde_json::from_str(&good).unwrap();
    m["sequence"] = 1000.into();
    std::fs::write(device.path(), m.to_string()).unwrap();
    let report = a.sync(dir.path());
    assert_eq!(report.repaired.len(), 1);
    assert!(report.sequence < 10, "{report:?}");

    // Left out of the history, an old version would look like an edit made elsewhere.
    a.edit(id, "newer");
    a.sync(dir.path());
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["replaces"].as_array().unwrap().len(), 1);
    v["replaces"] = serde_json::json!([]);
    std::fs::write(&path, v.to_string()).unwrap();
    let report = a.sync(dir.path());
    assert_eq!((report.repaired, report.conflicts), (vec![name], 0));
    assert_eq!(a.labels(), ["newer"]);
}

/// Review R17: one such file stopped every sync on every device.
#[test]
fn a_damaged_file_is_repaired_by_whoever_has_the_item_and_is_no_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let web = a.add("web").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());
    let path = item_file(dir.path(), &a, web);
    let name = format!("items/{web}.json");
    let cut = |path: &Path| {
        let good = std::fs::read(path).unwrap();
        std::fs::write(path, &good[..good.len() / 2]).unwrap();
    };

    // An edit that b hasn't got arrives damaged. b's older version is written, and a, which
    // knows better, sends the edit again.
    a.edit(web, "edited");
    let new = a.add("new").id;
    a.sync(dir.path());
    cut(&path);
    let new_file = item_file(dir.path(), &a, new);
    std::fs::write(&new_file, "").unwrap();
    let r = b.sync(dir.path());
    assert_eq!(r.repaired, [name.as_str()]);
    // b never had this one: named, left alone, and nothing is deleted.
    assert_eq!(r.damaged, [format!("items/{new}.json")]);
    assert_eq!((r.ignored_files, b.labels()), (1, vec!["web".to_owned()]));
    assert!(new_file.exists());

    let r = a.sync(dir.path());
    assert_eq!((r.repaired.len(), r.damaged.len(), r.conflicts), (1, 0, 0));
    b.sync(dir.path());
    assert_eq!(a.labels(), ["edited", "new"]);
    assert_eq!(b.labels(), a.labels());

    // A device that joins gets what is good.
    cut(&path);
    assert_eq!(Device::join(dir.path()).labels(), ["new"]);
    a.sync(dir.path());

    // Damage to a deletion doesn't bring the item back.
    a.delete(web);
    a.sync(dir.path());
    b.sync(dir.path());
    cut(&path);
    b.sync(dir.path());
    a.sync(dir.path());
    assert_eq!(
        (a.labels(), b.labels()),
        (vec!["new".to_owned()], a.labels())
    );

    // Every device's own file, merged by Git.
    let devices = path.ancestors().nth(2).unwrap().join("devices");
    for e in std::fs::read_dir(devices).unwrap() {
        std::fs::write(e.unwrap().path(), "<<<<<<< HEAD").unwrap();
    }
    assert_eq!(a.sync(dir.path()).repaired.len(), 1);
    assert_eq!(b.sync(dir.path()).repaired.len(), 1);
    assert_eq!(a.sync(dir.path()).repaired.len(), 0);
}

/// It could be the only place that has somebody's newest edit.
#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_right_now_is_not_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let web = a.add("web").id;
    a.sync(dir.path());
    let path = item_file(dir.path(), &a, web);
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&path).is_ok() {
            return; // running as root
        }
        a.edit(web, "edited");
        a.add("other");
        let r = a.sync(dir.path());
        assert_eq!((r.damaged.len(), r.repaired.len(), r.sent), (1, 0, 1));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(a.sync(dir.path()).sent, 1);
        assert_eq!(Device::join(dir.path()).labels(), ["edited", "other"]);
    }
}

#[test]
fn syncthing_conflict_files_are_reported_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let path = item_file(dir.path(), &a, id);
    let odd = path.with_file_name(format!("{id}.sync-conflict-20261222-101010-ABCDEFG.json"));
    std::fs::copy(&path, &odd).unwrap();
    assert_eq!(a.sync(dir.path()).ignored_files, 1);
    assert!(odd.exists());
}

#[test]
fn a_new_master_password_reaches_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.vault.vault_id();
    let (_, header) = a.store.get_vault(id).unwrap();
    let new = SecretString::from("a brand new password");
    let header = change_password(&header, &a.vault, &new, KdfParams::owasp_floor()).unwrap();
    a.store.update_header(&header).unwrap();
    a.sync(dir.path());
    let store = VaultStore::open_in_memory().unwrap();
    assert!(join_vault(&store, dir.path(), id, &SecretString::from(PASSWORD)).is_err());
    assert!(join_vault(&store, dir.path(), id, &new).is_ok());
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

/// Whoever can write to the folder can put links in it. Syncthing copies them between computers.
#[cfg(unix)]
#[test]
fn a_link_in_the_folder_never_leads_to_another_file() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let mine = dir.path().join("mine.txt");
    std::fs::write(&mine, "precious").unwrap();
    let web = a.add("web");
    let item = item_file(dir.path(), &a, web.id);
    let vault = dir.path().join(a.vault.vault_id().to_string());
    symlink(&mine, item.with_extension("tmp")).unwrap();
    symlink(&mine, vault.join("vault.tmp")).unwrap();

    a.sync(dir.path());
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "precious");
    assert!(!item.symlink_metadata().unwrap().is_symlink());
    assert_eq!(Device::join(dir.path()).labels(), ["web"]);
}

/// `/dev/zero` says it is empty and never ends.
#[cfg(unix)]
#[test]
fn a_file_that_never_ends_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let web = a.add("web");
    a.sync(dir.path());
    let item = item_file(dir.path(), &a, web.id);
    std::fs::remove_file(&item).unwrap();
    std::os::unix::fs::symlink("/dev/zero", &item).unwrap();
    assert_eq!(a.sync(dir.path()).repaired.len(), 1);
    assert!(item.symlink_metadata().unwrap().is_file());
}

/// Two folders that a sync program keeps the same, one per computer. The files of `from` win.
fn replicate(from: &Path, to: &Path) {
    copy_dir(from, to);
}

fn has(d: &Device, text: &str) -> bool {
    d.labels().iter().any(|l| l.contains(text))
}

/// Review R1.
#[test]
fn an_edit_made_while_the_replicas_were_apart_survives() {
    let (fa, fb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Device::first(fa.path());
    let id = a.add("web").id;
    a.sync(fa.path());
    replicate(fa.path(), fb.path());
    let b = Device::join(fb.path());

    b.edit(id, "from-b");
    b.sync(fb.path());
    a.edit(id, "a-1");
    a.sync(fa.path());
    a.edit(id, "from-a");
    a.sync(fa.path());
    replicate(fa.path(), fb.path());

    assert_eq!(b.sync(fb.path()).conflicts, 1);
    replicate(fb.path(), fa.path());
    a.sync(fa.path());
    assert_eq!(a.labels(), b.labels());
    assert_eq!(a.labels().len(), 2);
    assert!(has(&a, "from-a") && has(&a, "from-b"));
}

/// Both settle the same conflict before they hear of each other.
#[test]
fn a_conflict_settled_on_both_computers_gives_one_copy() {
    let (fa, fb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Device::first(fa.path());
    let id = a.add("web").id;
    a.sync(fa.path());
    replicate(fa.path(), fb.path());
    let b = Device::join(fb.path());
    a.edit(id, "from-a");
    a.sync(fa.path());
    b.edit(id, "from-b");
    b.sync(fb.path());
    let crossed = tempfile::tempdir().unwrap();
    replicate(fb.path(), crossed.path());
    replicate(fa.path(), fb.path());
    replicate(crossed.path(), fa.path());
    assert_eq!(a.sync(fa.path()).conflicts, 1);
    assert_eq!(b.sync(fb.path()).conflicts, 1);
    assert_eq!(a.labels(), b.labels());

    // Deleting the copy on one of them is final.
    let copy = a
        .store
        .list_items(&a.vault)
        .unwrap()
        .into_iter()
        .map(|(m, _)| m.id)
        .find(|i| *i != id)
        .unwrap();
    a.delete(copy);
    a.sync(fa.path());
    replicate(fa.path(), fb.path());
    let r = b.sync(fb.path());
    assert_eq!((r.conflicts, b.labels().len()), (0, 1));
    assert_eq!(a.labels(), b.labels());
}

/// Review R2.
#[test]
fn a_newer_file_from_the_other_computer_is_not_going_back() {
    let (fa, fb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Device::first(fa.path());
    a.add("web");
    a.sync(fa.path());
    replicate(fa.path(), fb.path());
    let b = Device::join(fb.path());
    a.add("a1");
    a.sync(fa.path());
    a.add("a2");
    a.sync(fa.path());
    b.add("b1");
    b.sync(fb.path());
    replicate(fb.path(), fa.path());
    a.sync(fa.path());
    assert_eq!(a.labels(), ["a1", "a2", "b1", "web"]);
}

/// Review R3.
#[test]
fn an_edit_survives_moving_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let (one, two) = (root.path().join("one"), root.path().join("two"));
    std::fs::create_dir(&one).unwrap();
    let a = Device::first(&one);
    let id = a.add("web").id;
    a.sync(&one);
    let b = Device::join(&one);
    std::fs::rename(&one, &two).unwrap();
    b.edit(id, "from-b");
    a.edit(id, "a-1");
    a.edit(id, "from-a");
    a.sync(&two);
    assert_eq!(b.sync(&two).conflicts, 1);
    assert!(has(&b, "from-a") && has(&b, "from-b"));

    // The check for an older folder moved along.
    copy_dir(&two, &root.path().join("old"));
    b.edit(id, "newer");
    b.sync(&two);
    std::fs::remove_dir_all(&two).unwrap();
    let r = sync_vault(
        &b.store,
        &b.vault,
        &root.path().join("old"),
        core_sync::Accept::default(),
    );
    assert!(matches!(r, Err(SyncError::RollbackDetected { .. })));
}

/// Review R4.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_does_not_multiply_copies() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());
    a.edit(id, "from-a");
    a.sync(dir.path());
    b.edit(id, "from-b");
    for _ in 0..3 {
        // Root may write anywhere, so permissions prove nothing in a container.
        let contents = core_sync::read_folder(dir.path(), b.vault.vault_id()).unwrap();
        let _never_written =
            core_sync::merge_folder(&b.store, &b.vault, contents, core_sync::Accept::default())
                .unwrap();
        assert_eq!(b.labels().len(), 2, "{:?}", b.labels());
    }
    b.sync(dir.path());
    a.sync(dir.path());
    assert_eq!(a.labels(), b.labels());
    assert_eq!(a.labels().len(), 2);
}

/// Review R5.
#[test]
fn a_restored_backup_survives_the_next_sync() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    let gone = a.add("deleted by mistake").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());
    let backup = a.store.list_items(&a.vault).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    a.edit(id, "newer");
    a.delete(gone);
    a.sync(dir.path());

    let r = a.store.restore_items(&a.vault, &backup).unwrap();
    assert_eq!((r.restored, r.newer_here, r.unchanged), (1, 1, 0));
    let expected = ["deleted by mistake", "newer", "web (from backup)"];
    assert_eq!(a.labels(), expected);
    a.sync(dir.path());
    b.sync(dir.path());
    a.sync(dir.path());
    assert_eq!(a.labels(), expected);
    assert_eq!(b.labels(), expected);
}

#[test]
fn whoever_deletes_an_edit_they_have_seen_means_it() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.add("web").id;
    a.sync(dir.path());
    let b = Device::join(dir.path());
    a.edit(id, "again");
    a.sync(dir.path());
    b.sync(dir.path());
    b.delete(id);
    b.sync(dir.path());
    a.sync(dir.path());
    assert!(a.labels().is_empty() && b.labels().is_empty());
}

/// A database put back from an old copy of the disk, or copied to a second computer.
#[test]
fn a_copied_database_never_passes_for_the_first_one() {
    let root = tempfile::tempdir().unwrap();
    let (db, copied) = (root.path().join("a.db"), root.path().join("b.db"));
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    let mut a = Device::first(&folder);
    let (info, header) = a.store.get_vault(a.vault.vault_id()).unwrap();
    a.store = VaultStore::open(&db).unwrap();
    a.store.create_vault(&info, &header).unwrap();
    let id = a.add("web").id;
    a.sync(&folder);

    drop(std::mem::replace(
        &mut a.store,
        VaultStore::open_in_memory().unwrap(),
    ));
    std::fs::copy(&db, &copied).unwrap();
    a.store = VaultStore::open(&db).unwrap();
    let (_, vault, _) = join_vault(
        &VaultStore::open_in_memory().unwrap(),
        &folder,
        info.id,
        &SecretString::from(PASSWORD),
    )
    .unwrap();
    let b = Device {
        store: VaultStore::open(&copied).unwrap(),
        vault,
    };

    a.edit(id, "one");
    b.edit(id, "two");
    a.sync(&folder);
    a.edit(id, "one more");
    a.sync(&folder);
    assert_eq!(b.sync(&folder).conflicts, 1);
    a.sync(&folder);
    assert_eq!(a.labels(), b.labels());
    assert!(has(&a, "one more") && has(&a, "two"), "{:?}", a.labels());
}

#[test]
fn an_older_format_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    a.add("web");
    let vault = dir.path().join(a.vault.vault_id().to_string());
    std::fs::write(vault.join("manifest.json"), r#"{"format_version":2}"#).unwrap();
    let r = sync_vault(&a.store, &a.vault, dir.path(), core_sync::Accept::default());
    assert!(matches!(r, Err(SyncError::UnsupportedFormat(2))));
    assert_eq!(a.labels(), ["web"]);
}

fn password(d: &Device) -> impl Fn(&str) -> bool {
    let (_, header) = d.store.get_vault(d.vault.vault_id()).unwrap();
    move |p| core_vault::unlock_with_password(&header, &SecretString::from(p)).is_ok()
}

fn set_password(d: &Device, new: &str) {
    let (_, header) = d.store.get_vault(d.vault.vault_id()).unwrap();
    let new = SecretString::from(new);
    let header = change_password(&header, &d.vault, &new, KdfParams::owasp_floor()).unwrap();
    d.store.update_header(&header).unwrap();
}

#[test]
fn a_new_password_and_a_new_recovery_key_both_reach_everybody() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let b = Device::join(dir.path());
    let vault_file = dir
        .path()
        .join(a.vault.vault_id().to_string())
        .join("vault.json");
    let first = std::fs::read(&vault_file).unwrap();

    set_password(&a, "set on a");
    let (_, header) = b.store.get_vault(b.vault.vault_id()).unwrap();
    let (header, key) = core_vault::rotate_recovery_key(&header, &b.vault).unwrap();
    b.store.update_header(&header).unwrap();
    a.sync(dir.path());
    let r = b.sync(dir.path());
    assert!(r.password_changed && !r.recovery_changed);
    let r = a.sync(dir.path());
    assert!(r.recovery_changed && !r.password_changed);
    for d in [&a, &b] {
        let opens = password(d);
        assert!(opens("set on a") && !opens(PASSWORD));
        let (_, header) = d.store.get_vault(d.vault.vault_id()).unwrap();
        assert!(core_vault::unlock_with_recovery(&header, &key).is_ok());
        let r = d.sync(dir.path());
        assert!(!r.password_changed && !r.recovery_changed);
    }

    // Neither an old file nor rubbish locks anybody out or brings the old password back.
    let mut forged: serde_json::Value = serde_json::from_slice(&first).unwrap();
    forged["header"]["password_revision"] = 99.into();
    for bad in [first, forged.to_string().into_bytes(), b"rubbish".to_vec()] {
        std::fs::write(&vault_file, bad).unwrap();
        let r = b.sync(dir.path());
        assert!(!r.password_changed);
        assert!(password(&b)("set on a"));
        let new = VaultStore::open_in_memory().unwrap();
        let opened = join_vault(
            &new,
            dir.path(),
            a.vault.vault_id(),
            &SecretString::from("set on a"),
        );
        assert!(opened.is_ok(), "the folder has the right one again");
    }
}

#[test]
fn an_edit_on_top_of_what_the_other_kept_makes_no_needless_copy() {
    let (fa, fb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Device::first(fa.path());
    let id = a.add("web").id;
    a.sync(fa.path());
    replicate(fa.path(), fb.path());
    let b = Device::join(fb.path());
    a.edit(id, "from-a");
    std::thread::sleep(std::time::Duration::from_millis(5));
    b.edit(id, "from-b");
    b.sync(fb.path());
    replicate(fb.path(), fa.path());
    assert_eq!(a.sync(fa.path()).conflicts, 1); // keeps "from-b"
    b.edit(id, "b again");
    b.sync(fb.path());
    replicate(fa.path(), fb.path());
    assert_eq!(b.sync(fb.path()).conflicts, 0, "b replaced its own edit");
    assert_eq!(b.labels(), ["b again", "from-a (other device)"]);
}

/// Review R20: it is said once, so an error must not swallow it.
#[test]
fn a_password_taken_over_is_told_even_if_the_folder_cannot_be_written() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let b = Device::join(dir.path());
    set_password(&a, "a brand new password");
    a.sync(dir.path());
    let merge = || {
        let contents = core_sync::read_folder(dir.path(), b.vault.vault_id()).unwrap();
        core_sync::merge_folder(&b.store, &b.vault, contents, core_sync::Accept::default()).unwrap()
    };
    let full = || Err(std::io::Error::other("no space left").into());
    let r = merge().finish(&b.store, full()).unwrap();
    assert!(r.password_changed && r.not_written.unwrap().contains("no space left"));
    // Otherwise it is an ordinary error.
    b.add("web");
    assert!(merge().finish(&b.store, full()).is_err());
    assert_eq!(b.sync(dir.path()).not_written, None);
}

/// Whoever reads the wrapped key can guess master passwords at home.
#[cfg(unix)]
#[test]
fn nobody_else_on_the_computer_can_read_the_folder() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let web = a.add("web").id;
    a.sync(dir.path());
    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
    let item = item_file(dir.path(), &a, web);
    assert_eq!(mode(&item), 0o600);
    assert_eq!(mode(item.parent().unwrap()), 0o700);
    assert_eq!(
        mode(&item.parent().unwrap().parent().unwrap().join("vault.json")),
        0o600
    );
}

/// Someone cleaned up on one computer, and the other one emptied itself without a word.
#[test]
fn deletions_that_would_empty_a_vault_are_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let ids: Vec<_> = (0..8).map(|n| a.add(&format!("h{n}")).id).collect();
    a.sync(dir.path());
    let b = Device::join(dir.path());

    // Everyday tidying goes through.
    a.delete(ids[0]);
    a.delete(ids[1]);
    a.sync(dir.path());
    assert_eq!(b.sync(dir.path()).received, 2);

    for id in &ids[2..7] {
        a.delete(*id);
    }
    a.sync(dir.path());
    b.add("new here");
    let asked =
        sync_vault(&b.store, &b.vault, dir.path(), core_sync::Accept::default()).unwrap_err();
    assert!(matches!(
        asked,
        SyncError::ManyDeletions { deleted: 5, of: 7 }
    ));
    assert_eq!(b.labels().len(), 7);

    // A yes to the other question is none to this one.
    let older = core_sync::Accept {
        older: true,
        deletions: false,
    };
    assert!(matches!(
        sync_vault(&b.store, &b.vault, dir.path(), older),
        Err(SyncError::ManyDeletions { .. })
    ));
    let accept = core_sync::Accept {
        older: false,
        deletions: true,
    };
    sync_vault(&b.store, &b.vault, dir.path(), accept).unwrap();
    assert_eq!(b.labels(), ["h7", "new here"]);
}

/// The header can't be checked before the password is used, so it could ask for any work.
#[test]
fn a_planted_header_cannot_take_the_computer_down() {
    let dir = tempfile::tempdir().unwrap();
    let a = Device::first(dir.path());
    let id = a.vault.vault_id();
    let path = dir.path().join(id.to_string()).join("vault.json");
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["header"]["kdf"]["m_kib"] = (4 * 1024 * 1024).into();
    std::fs::write(&path, file.to_string()).unwrap();
    let store = VaultStore::open_in_memory().unwrap();
    let joined = join_vault(&store, dir.path(), id, &SecretString::from(PASSWORD));
    assert!(matches!(joined, Err(SyncError::TooMuchWork)));
}
