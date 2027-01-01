//! What the page may not do, whatever it asks for. The page is trusted less than this side.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;

use core_domain::KnownHost;
use tauri::Url;
use uuid::Uuid;

/// Where the window may go: nowhere. The content policy doesn't stop a page from sending the
/// window to a website, which could copy Acorn's look and ask for the master password.
pub(crate) fn stays_in_app(url: &Url) -> bool {
    match url.scheme() {
        "tauri" | "about" => true,
        // Windows serves the app from the first; the second is the development server. On other
        // systems the first is whatever listens on this computer, or behind a tunnel.
        "http" => {
            (cfg!(windows) && url.host_str() == Some("tauri.localhost") && url.port().is_none())
                || (cfg!(debug_assertions)
                    && url.host_str() == Some("127.0.0.1")
                    && url.port() == Some(1420))
        }
        _ => false,
    }
}

/// Keys that servers showed and nobody has decided about. Only these can be trusted, so the
/// page can't make up a key for a server.
#[derive(Default)]
pub(crate) struct OfferedKeys(Mutex<Vec<KnownHost>>);

impl OfferedKeys {
    /// Dialogs nobody answers don't pile up.
    const MAX: usize = 32;

    pub(crate) fn offer(&self, key: KnownHost) {
        if let Ok(mut keys) = self.0.lock() {
            keys.retain(|k| (&k.pattern, k.port) != (&key.pattern, key.port));
            if keys.len() >= Self::MAX {
                keys.remove(0);
            }
            keys.push(key);
        }
    }

    /// The offered key with these properties. Each can be taken once.
    pub(crate) fn take(
        &self,
        host: &str,
        port: u16,
        algorithm: &str,
        public_key: &str,
    ) -> Option<KnownHost> {
        let mut keys = self.0.lock().ok()?;
        let at = keys.iter().position(|k| {
            k.pattern == host
                && k.port.get() == port
                && k.algorithm == algorithm
                && k.public_key == public_key
        })?;
        Some(keys.remove(at))
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut keys) = self.0.lock() {
            keys.clear();
        }
    }
}

const BACKUP_START: &[u8] = b"age-encryption.org/";

fn is_backup(path: &Path) -> bool {
    let mut start = [0; BACKUP_START.len()];
    path.is_file()
        && File::open(path)
            .and_then(|mut f| f.read_exact(&mut start))
            .is_ok()
        && start == BACKUP_START
}

/// Write a backup that only this user can read. Replaces an older backup, never another file.
pub(crate) fn write_backup(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if path.symlink_metadata().is_ok() && !is_backup(path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "there is already a file with this name that isn't a backup",
        ));
    }
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}.part", Uuid::now_v7()));
    let part = Path::new(&part);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(part)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(part, path));
    if written.is_err() {
        let _ = std::fs::remove_file(part);
    }
    written
}

/// A crash must not write passwords and keys to the disk. The kernel then leaves the memory out
/// of the core dump, here and in the web view's processes, which inherit this.
pub(crate) fn no_memory_in_core_dumps() {
    #[cfg(target_os = "linux")]
    if let Err(e) = std::fs::write("/proc/self/coredump_filter", "0") {
        tracing::warn!(error = %e, "core dumps stay as they are");
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{KnownHostMarker, Port, Timestamp};

    use super::*;

    #[test]
    fn the_window_never_leaves_the_app() {
        for ok in [
            "tauri://localhost",
            "tauri://localhost/index.html#x",
            "about:blank",
        ] {
            assert!(stays_in_app(&Url::parse(ok).unwrap()), "{ok}");
        }
        // Elsewhere that name is any program that listens on this computer, or a tunnel.
        let windows = stays_in_app(&Url::parse("http://tauri.localhost/").unwrap());
        assert_eq!(windows, cfg!(windows));
        for bad in [
            "https://evil.example/?vault=x",
            "http://tauri.localhost.evil.example/",
            "http://127.0.0.1:8080/",
            "http://tauri.localhost:8080/",
            "file:///etc/passwd",
            "data:text/html,x",
            "javascript:alert(1)",
        ] {
            assert!(!stays_in_app(&Url::parse(bad).unwrap()), "{bad}");
        }
    }

    fn key(host: &str, public_key: &str) -> KnownHost {
        KnownHost {
            pattern: host.into(),
            port: Port::SSH,
            algorithm: "ssh-ed25519".into(),
            public_key: public_key.into(),
            marker: KnownHostMarker::Trusted,
            added_at: Timestamp(1),
            comment: None,
            newer: core_domain::Newer::default(),
        }
    }

    #[test]
    fn only_a_key_that_a_server_showed_can_be_trusted() {
        let offered = OfferedKeys::default();
        let take = |host, key| offered.take(host, 22, "ssh-ed25519", key).is_some();
        assert!(!take("db", "AAAA"), "nobody showed it");
        offered.offer(key("db", "AAAA"));
        assert!(!take("db", "BBBB"), "another key");
        assert!(!take("*", "AAAA"), "another server");
        assert!(take("db", "AAAA"));
        assert!(!take("db", "AAAA"), "only once");

        offered.offer(key("db", "AAAA"));
        offered.offer(key("db", "BBBB"));
        assert!(!take("db", "AAAA"), "the server has shown another since");
        offered.clear();
        assert!(!take("db", "BBBB"));

        for n in 0..100 {
            offered.offer(key(&format!("h{n}"), "AAAA"));
        }
        assert_eq!(offered.0.lock().unwrap().len(), OfferedKeys::MAX);
    }

    #[test]
    fn a_backup_replaces_only_a_backup_and_is_private() {
        let dir = std::env::temp_dir().join(format!("acorn-backup-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let shell = dir.join(".bashrc");
        std::fs::write(&shell, "precious").unwrap();
        assert!(write_backup(&shell, b"age-encryption.org/v1 x").is_err());
        assert_eq!(std::fs::read_to_string(&shell).unwrap(), "precious");
        assert!(write_backup(&dir, b"x").is_err(), "a folder");

        let backup = dir.join("acorn.age");
        write_backup(&backup, b"age-encryption.org/v1 one").unwrap();
        write_backup(&backup, b"age-encryption.org/v1 two").unwrap();
        assert!(std::fs::read(&backup).unwrap().ends_with(b"two"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "nothing left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = backup.metadata().unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_core_dump_holds_no_memory() {
        no_memory_in_core_dumps();
        let filter = std::fs::read_to_string("/proc/self/coredump_filter").unwrap();
        assert_eq!(filter.trim(), "00000000");
    }
}
