//! How this computer draws: with its graphics chip, or plainly with the processor.

/// `WebKitGTK` draws every page the way games do. Without a chip the processor plays the chip, for
/// 330 MB with one session open instead of 165. This turns it off (measured 2026-12-23).
#[cfg(target_os = "linux")]
const PLAIN_DRAWING: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// A chip costs about 60 MB more as well. That is nothing, except on a computer sold with 2 GB.
#[cfg(target_os = "linux")]
const SMALL_MEMORY_KB: u64 = 2_200_000;

/// Whether terminals should draw with the graphics chip. Without one, `WebGL` runs on the
/// processor: half as fast for a terminal as plain text in the page, and 140 MB more memory. The
/// page can't tell: `WebKit` reports the same made-up chip everywhere.
#[tauri::command]
pub fn graphics_chip() -> bool {
    #[cfg(target_os = "linux")]
    {
        !is_plain(std::env::var(PLAIN_DRAWING).ok().as_deref()) && !draws_better_plainly()
    }
    #[cfg(not(target_os = "linux"))]
    true
}

/// Start again with plain drawing where that is better. `WebKit` reads the choice from the
/// environment, which a program can only change safely for a new one. Call this first: there must
/// be no window yet. Somebody who set the variable, to whatever, keeps their choice.
#[cfg(target_os = "linux")]
pub fn choose_drawing() {
    use std::os::unix::process::CommandExt;

    if std::env::var_os(PLAIN_DRAWING).is_some() || !draws_better_plainly() {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut args = std::env::args_os();
    let name = args.next().unwrap_or_else(|| program.clone().into());
    // Only comes back if it failed. Then the app is heavier, but works.
    let error = std::process::Command::new(program)
        .arg0(name)
        .args(args)
        .env(PLAIN_DRAWING, "1")
        .exec();
    tracing::warn!(%error, "couldn't switch to plain drawing");
}

/// As `WebKit` reads it: set to anything but 0.
#[cfg(target_os = "linux")]
fn is_plain(value: Option<&str>) -> bool {
    value.is_some_and(|v| v != "0")
}

#[cfg(target_os = "linux")]
fn draws_better_plainly() -> bool {
    let software = std::env::var("LIBGL_ALWAYS_SOFTWARE").is_ok_and(|v| v != "0" && v != "false");
    let memory = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    software || !has_render_node() || memory_kb(&memory).is_some_and(|kb| kb < SMALL_MEMORY_KB)
}

#[cfg(target_os = "linux")]
fn memory_kb(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// The kernel makes `renderD…` for a chip that can draw, not for a mere screen.
#[cfg(target_os = "linux")]
fn has_render_node() -> bool {
    // Nvidia's own driver may come without the usual folder.
    std::path::Path::new("/dev/nvidia0").exists()
        || has_entry(std::path::Path::new("/dev/dri"), "renderD")
}

#[cfg(target_os = "linux")]
fn has_entry(dir: &std::path::Path, prefix: &str) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with(prefix))
    })
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::{SMALL_MEMORY_KB, has_entry, is_plain, memory_kb};

    #[test]
    fn a_screen_alone_is_not_a_chip_that_draws() {
        let dir = std::env::temp_dir().join(format!("acorn-dri-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        assert!(!has_entry(&dir.join("missing"), "renderD"));
        std::fs::write(dir.join("card0"), "").expect("a file");
        assert!(!has_entry(&dir, "renderD"));
        std::fs::write(dir.join("renderD128"), "").expect("a file");
        assert!(has_entry(&dir, "renderD"));
        std::fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn plain_drawing_is_read_as_webkit_reads_it() {
        assert!(!is_plain(None));
        assert!(!is_plain(Some("0")));
        assert!(is_plain(Some("1")));
    }

    #[test]
    fn a_computer_with_two_gigabytes_is_small() {
        let kb = memory_kb("MemTotal:        1996532 kB\nMemFree:  100 kB\n");
        assert_eq!(kb, Some(1_996_532));
        assert!(kb.is_some_and(|kb| kb < SMALL_MEMORY_KB));
        assert!(memory_kb("MemTotal: 3911240 kB\n").is_some_and(|kb| kb > SMALL_MEMORY_KB));
        assert_eq!(memory_kb("something else"), None);
    }

    /// After an update of Tauri, the changed copy may silently no longer be the one in use.
    #[test]
    fn webkit_empties_its_caches() {
        let lock = include_str!("../Cargo.lock").replace('\r', "");
        let wry: Vec<_> = lock
            .split("\n\n")
            .filter(|p| p.contains("name = \"wry\"\n"))
            .collect();
        assert_eq!(wry.len(), 1, "one wry: see vendor/wry/README.md");
        assert!(
            !wry[0].contains("source = "),
            "the patched copy is unused: see vendor/wry/README.md"
        );
    }
}
