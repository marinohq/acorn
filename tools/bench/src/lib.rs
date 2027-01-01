//! The same work for the memory tests (`tests/heap.rs`) and the timings (`benches/core.rs`).

use std::path::Path;

use core_domain::{
    Host, Hostname, ItemId, ItemMeta, ItemPayload, Label, Port, Timestamp, VaultId, VaultInfo,
};
use core_mosh::{Aes128Ocb3, Direction, Packet};
use core_ssh::KnownHostsFile;
use core_sshconfig::ParseOptions;
use core_store::VaultStore;
use core_sync::{Accept, sync_vault};
use core_vault::{KdfParams, SealedItem, UnlockedVault, VaultHeader, create_vault};
use secrecy::SecretString;

/// A vault and `n` servers in it, encrypted.
///
/// # Panics
/// If the fixed names stopped being valid.
#[must_use]
#[allow(clippy::expect_used)]
pub fn vault_with(n: usize) -> (UnlockedVault, Vec<(ItemMeta, SealedItem)>) {
    let (_, vault) = new_vault();
    let items = (0..n)
        .map(|i| {
            let (meta, payload) = server(vault.vault_id(), i);
            let sealed = vault.seal(&meta, &payload).expect("sealed");
            (meta, sealed)
        })
        .collect();
    (vault, items)
}

#[allow(clippy::expect_used)]
fn new_vault() -> (VaultHeader, UnlockedVault) {
    let password = SecretString::from("correct horse battery staple".to_owned());
    let made = create_vault(VaultId::new(), &password, KdfParams::owasp_floor());
    let (header, vault, _) = made.expect("a vault");
    (header, vault)
}

#[allow(clippy::expect_used)]
fn server(vault_id: VaultId, i: usize) -> (ItemMeta, ItemPayload) {
    let payload = ItemPayload::Host(Host::new(
        Label::new(format!("web-{i}")).expect("a label"),
        Hostname::new(format!("web-{i}.example.com")).expect("a host name"),
    ));
    let meta = ItemMeta {
        id: ItemId::new(),
        vault_id,
        kind: payload.kind(),
        schema_version: 1,
        revision: 1,
        created_at: Timestamp(0),
        updated_at: Timestamp(0),
        deleted: false,
    };
    (meta, payload)
}

/// A vault with `n` servers in a database in `dir`, already synced with a folder there.
///
/// # Panics
/// If the disk is full, or the fixed names stopped being valid.
#[must_use]
#[allow(clippy::expect_used)]
pub fn synced_vault(dir: &Path, n: usize) -> (VaultStore, UnlockedVault) {
    let store = VaultStore::open(&dir.join("vault.db")).expect("a database");
    let (header, vault) = new_vault();
    let info = VaultInfo {
        id: vault.vault_id(),
        name: Label::new("Personal").expect("a label"),
        created_at: Timestamp(0),
    };
    store.create_vault(&info, &header).expect("stored");
    for i in 0..n {
        let (meta, payload) = server(info.id, i);
        store.put_item(&vault, &meta, &payload).expect("stored");
    }
    sync_vault(&store, &vault, dir, Accept::default()).expect("synced");
    (store, vault)
}

/// Decrypts everything, as unlocking does.
///
/// # Panics
/// If an item can't be opened.
#[must_use]
#[allow(clippy::expect_used)]
pub fn open_all(vault: &UnlockedVault, items: &[(ItemMeta, SealedItem)]) -> Vec<ItemPayload> {
    items
        .iter()
        .map(|(meta, sealed)| vault.open(meta, sealed).expect("opened"))
        .collect()
}

/// A `known_hosts` file with `n` servers.
#[must_use]
pub fn known_hosts_text(n: usize) -> String {
    const KEY: &str = "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
    (0..n)
        .map(|i| format!("web-{i}.example.com ssh-ed25519 {KEY}\n"))
        .collect()
}

/// Looks up the last server of the file: the slowest one to find.
#[must_use]
pub fn find_last(file: &KnownHostsFile, n: usize) -> usize {
    file.matching(&format!("web-{}.example.com", n - 1), Port::SSH)
        .len()
}

/// An `ssh_config` with `n` servers and a block that applies to all.
#[must_use]
pub fn ssh_config_text(n: usize) -> String {
    let mut text: String = (0..n)
        .map(|i| {
            format!(
                "Host web-{i}\n  HostName 10.0.{}.{}\n  User deploy\n  Port 2222\n",
                i / 250,
                i % 250
            )
        })
        .collect();
    text.push_str("Host *\n  ServerAliveInterval 30\n");
    text
}

/// Reads such a file and works out the settings of every server.
#[must_use]
pub fn read_ssh_config(text: &str) -> usize {
    core_sshconfig::parse_str(text, &ParseOptions::default())
        .resolve_all()
        .to_domain()
        .0
        .len()
}

/// One Mosh packet of a usual size, there and back.
///
/// # Panics
/// If the packet can't be sealed or opened again.
#[must_use]
#[allow(clippy::expect_used)]
pub fn mosh_round_trip(cipher: &Aes128Ocb3, seq: u64) -> usize {
    let packet = Packet {
        direction: Direction::ServerToClient,
        seq,
        timestamp: 1,
        timestamp_reply: 2,
        fragment_id: seq,
        fragment_num: 0,
        is_final: true,
        payload: vec![b'x'; 1200],
    };
    let sealed = core_mosh::packet::seal_packet(cipher, &packet).expect("sealed");
    core_mosh::packet::open_packet(cipher, &sealed)
        .expect("opened")
        .payload
        .len()
}
