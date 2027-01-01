//! `./dev bench`: how long the work of the core crates takes.

use std::hint::black_box;

use acorn_bench as work;
use core_mosh::Aes128Ocb3;
use core_ssh::KnownHostsFile;
use core_store::VaultIndex;
use core_sync::{Accept, merge_folder, read_folder};
use criterion::{BatchSize, Criterion, criterion_group, criterion_main};

#[allow(clippy::expect_used)]
fn core(c: &mut Criterion) {
    let (vault, items) = work::vault_with(1000);
    c.bench_function("vault: open 1000 items", |b| {
        b.iter(|| work::open_all(&vault, black_box(&items)).len());
    });

    // What an automatic sync does every minute while nothing has changed.
    let dir = tempfile::tempdir().expect("a folder");
    let (store, vault) = work::synced_vault(dir.path(), 1000);
    let id = vault.vault_id();
    c.bench_function("sync: read a folder with 1000 items", |b| {
        b.iter(|| read_folder(dir.path(), id).expect("read"));
    });
    c.bench_function("sync: settle 1000 items, nothing new", |b| {
        b.iter_batched(
            || read_folder(dir.path(), id).expect("read"),
            |folder| merge_folder(&store, &vault, folder, Accept::default()).expect("settled"),
            BatchSize::LargeInput,
        );
    });
    c.bench_function("store: load 1000 items", |b| {
        b.iter(|| VaultIndex::from_items(store.list_items(&vault).expect("loaded")));
    });

    let text = work::known_hosts_text(1000);
    c.bench_function("ssh: read known_hosts with 1000 servers", |b| {
        b.iter(|| KnownHostsFile::parse(black_box(&text)).entries().len());
    });
    let file = KnownHostsFile::parse(&text);
    c.bench_function("ssh: find a server among 1000", |b| {
        b.iter(|| work::find_last(black_box(&file), 1000));
    });

    let text = work::ssh_config_text(1000);
    c.bench_function("sshconfig: read 1000 servers", |b| {
        b.iter(|| work::read_ssh_config(black_box(&text)));
    });

    let cipher = Aes128Ocb3::new(&[7; 16]);
    c.bench_function("mosh: one packet there and back", |b| {
        b.iter(|| work::mosh_round_trip(&cipher, black_box(1)));
    });
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = core
}
criterion_main!(benches);
