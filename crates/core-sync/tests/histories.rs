//! Several devices edit, delete and sync in random order, through folders that a sync program
//! copies back and forth, sometimes from an old copy. No edit may disappear.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use core_domain::*;
use core_store::VaultStore;
use core_sync::{SyncError, sync_vault};
use core_vault::{KdfParams, UnlockedVault, create_vault};
use rand::rngs::StdRng;
use rand::seq::IndexedRandom;
use rand::{RngExt, SeedableRng};
use secrecy::SecretString;

const DEVICES: usize = 3;

fn host(label: &str) -> ItemPayload {
    ItemPayload::Host(Host::new(
        Label::new(label).unwrap(),
        Hostname::new("h.example").unwrap(),
    ))
}

/// Label without the marks that a conflict adds.
fn plain(label: &str) -> String {
    label.split(" (").next().unwrap().to_owned()
}

fn items(store: &VaultStore, vault: &UnlockedVault) -> BTreeMap<ItemId, (ItemMeta, String)> {
    store
        .list_items(vault)
        .unwrap()
        .into_iter()
        .map(|(m, p)| match p {
            ItemPayload::Host(h) => (m.id, (m, h.label.to_string())),
            _ => unreachable!(),
        })
        .collect()
}

fn sync(store: &VaultStore, vault: &UnlockedVault, folder: &Path) -> core_sync::SyncReport {
    match sync_vault(store, vault, folder, core_sync::Accept::default()) {
        Err(SyncError::RollbackDetected { .. }) => sync_vault(
            store,
            vault,
            folder,
            core_sync::Accept {
                older: true,
                deletions: true,
            },
        )
        .unwrap(),
        other => other.unwrap(),
    }
}

/// Copy files that differ, each with this chance.
fn copy_some(from: &Path, to: &Path, chance: f64, rng: &mut StdRng) {
    std::fs::create_dir_all(to).unwrap();
    let mut entries: Vec<_> = std::fs::read_dir(from)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_some(&path, &target, chance, rng);
        } else if rng.random_bool(chance) {
            std::fs::copy(path, target).unwrap();
        }
    }
}

fn run(seed: u64, info: &VaultInfo, header: &core_vault::VaultHeader, vault: &UnlockedVault) {
    let mut rng = StdRng::seed_from_u64(seed);
    let root = tempfile::tempdir().unwrap();
    let folder = |n: usize| -> PathBuf { root.path().join(n.to_string()) };
    let stores: Vec<_> = (0..DEVICES)
        .map(|n| {
            std::fs::create_dir(folder(n)).unwrap();
            let store = VaultStore::open_in_memory().unwrap();
            store.create_vault(info, header).unwrap();
            store
        })
        .collect();
    // One folder for all, or one each.
    let shared = rng.random_bool(0.3);
    let own = |n: usize| if shared { folder(0) } else { folder(n) };
    let old = root.path().join("old");

    let mut written = BTreeSet::new();
    // What a user replaced or deleted while looking at it.
    let mut dropped = BTreeSet::new();
    let steps = rng.random_range(10..60);
    for step in 0..steps {
        let n = rng.random_range(0..DEVICES);
        let store = &stores[n];
        let all: Vec<_> = items(store, vault).into_values().collect();
        match rng.random_range(0..11) {
            0 => {
                let label = format!("s{step}");
                let meta = ItemMeta::new(info.id, ItemKind::Host);
                store.put_item(vault, &meta, &host(&label)).unwrap();
                written.insert(label);
            }
            1..=3 => {
                if let Some((meta, was)) = all.choose(&mut rng) {
                    let label = format!("s{step}");
                    let mut meta = meta.bumped();
                    // Clocks are wrong now and then.
                    meta.updated_at = Timestamp(meta.updated_at.0 + rng.random_range(-50..50));
                    store.put_item(vault, &meta, &host(&label)).unwrap();
                    written.insert(label);
                    dropped.insert(plain(was));
                }
            }
            4 => {
                if let Some((meta, was)) = all.choose(&mut rng) {
                    store.delete_item(info.id, meta).unwrap();
                    dropped.insert(plain(was));
                }
            }
            5..=6 => {
                sync(store, vault, &own(n));
            }
            7 => {
                // The folder can't be written.
                let contents = core_sync::read_folder(&own(n), info.id).unwrap();
                let _lost = core_sync::merge_folder(
                    store,
                    vault,
                    contents,
                    core_sync::Accept {
                        older: true,
                        deletions: true,
                    },
                )
                .unwrap();
            }
            8 => {
                let to = rng.random_range(0..DEVICES);
                let chance = *[0.5, 1.0].choose(&mut rng).unwrap();
                if to != n {
                    copy_some(&folder(n), &folder(to), chance, &mut rng);
                }
            }
            9 => {
                // Both changed their folder, and each gets the other's files.
                let to = rng.random_range(0..DEVICES);
                if to != n {
                    sync(store, vault, &folder(n));
                    sync(&stores[to], vault, &folder(to));
                    let crossed = root.path().join("crossed");
                    copy_some(&folder(n), &crossed, 1.0, &mut rng);
                    copy_some(&folder(to), &folder(n), 1.0, &mut rng);
                    copy_some(&crossed, &folder(to), 1.0, &mut rng);
                    std::fs::remove_dir_all(&crossed).unwrap();
                }
            }
            _ => {
                if old.exists() && rng.random_bool(0.5) {
                    copy_some(&old, &own(n), 1.0, &mut rng);
                } else {
                    copy_some(&own(n), &old, 1.0, &mut rng);
                }
            }
        }
    }

    // Everybody is online again.
    for _ in 0..3 {
        for store in &stores {
            sync(store, vault, &folder(0));
        }
    }
    let views: Vec<Vec<String>> = stores
        .iter()
        .map(|s| {
            let r = sync_vault(s, vault, &folder(0), core_sync::Accept::default()).unwrap();
            assert_eq!(
                (r.sent, r.received, r.conflicts),
                (0, 0, 0),
                "seed {seed}: never comes to rest"
            );
            let mut v: Vec<_> = items(s, vault).into_values().map(|(_, l)| l).collect();
            v.sort();
            v
        })
        .collect();
    for v in &views {
        assert_eq!(v, &views[0], "seed {seed}: devices differ");
    }
    let mut times: BTreeMap<String, usize> = BTreeMap::new();
    for l in &views[0] {
        *times.entry(plain(l)).or_default() += 1;
    }
    for label in written.difference(&dropped) {
        assert!(times.contains_key(label), "seed {seed}: {label} is gone");
    }
    for (label, n) in times {
        assert_eq!(n, 1, "seed {seed}: {label} exists {n} times in {views:?}");
    }
}

#[test]
fn no_edit_disappears_and_no_copy_multiplies() {
    let id = VaultId::new();
    let (header, vault, _) =
        create_vault(id, &SecretString::from("pw"), KdfParams::owasp_floor()).unwrap();
    let info = VaultInfo {
        id,
        name: Label::new("P").unwrap(),
        created_at: Timestamp::now(),
    };
    // More with ACORN_SEEDS=5000, one with ACORN_SEED=17.
    let number = |name| std::env::var(name).ok().and_then(|n| n.parse().ok());
    if let Some(seed) = number("ACORN_SEED") {
        return run(seed, &info, &header, &vault);
    }
    for seed in 0..number("ACORN_SEEDS").unwrap_or(300) {
        run(seed, &info, &header, &vault);
    }
}
