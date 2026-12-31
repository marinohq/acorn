//! How much memory the core crates may take for a given amount of work. The limits are about
//! twice what was measured: they catch a copy too many or a leak, not a changed field.

use acorn_bench as work;
use core_mosh::Aes128Ocb3;
use core_ssh::KnownHostsFile;

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

const N: usize = 1000;

struct Used {
    /// In bytes, above what was there before.
    peak: usize,
    /// Still there afterwards, in bytes.
    kept: usize,
    /// How often memory was asked for.
    asked: u64,
}

fn measure<T>(name: &str, work: impl FnOnce() -> T) -> (T, Used) {
    let start = dhat::HeapStats::get();
    let before = start.curr_bytes;
    let out = work();
    let after = dhat::HeapStats::get();
    let used = Used {
        peak: after.max_bytes - before,
        kept: after.curr_bytes.saturating_sub(before),
        asked: after.total_blocks - start.total_blocks,
    };
    println!(
        "{name}: peak {}, kept {}, asked {} times",
        used.peak, used.kept, used.asked
    );
    (out, used)
}

// One test: the numbers belong to the whole process.
#[test]
fn memory_stays_within_its_limits() {
    let known = work::known_hosts_text(N);
    let config = work::ssh_config_text(N);
    let (vault, items) = work::vault_with(N);
    let cipher = Aes128Ocb3::new(&[7; 16]);
    let _heap = dhat::Profiler::builder().testing().build();

    let (n, used) = measure("mosh, 1000 packets", || {
        (0..1000)
            .map(|i| work::mosh_round_trip(&cipher, i))
            .sum::<usize>()
    });
    assert_eq!(n, 1_200_000);
    assert!(used.peak < 10_000);
    assert_eq!(used.kept, 0, "packets must not pile up");

    let (file, used) = measure("known_hosts", || KnownHostsFile::parse(&known));
    assert_eq!(work::find_last(&file, N), 1);
    assert!(used.kept < 900 * N);
    drop(file);

    let (open, used) = measure("vault items", || work::open_all(&vault, &items));
    assert_eq!(open.len(), N);
    assert!(used.kept < 900 * N);
    assert!(used.peak < used.kept + 10_000, "decrypted copies pile up");
    drop(open);

    // It asked 2 million times when every name was copied to compare it with every other.
    let (n, used) = measure("ssh_config", || work::read_ssh_config(&config));
    assert_eq!(n, N);
    assert!(used.peak < 2_400 * N);
    assert!(used.asked < 100 * N as u64);
    assert_eq!(used.kept, 0);
}
