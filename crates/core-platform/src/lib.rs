//! What differs between Linux, Windows and macOS: folders and finding programs.
//!
//! The desktop app and `acorn-tui` both use this, so they always open the same vault.
//! The rules are pure functions over an injected environment lookup, so every system can be
//! tested from any system.

mod crash;
mod links;
mod programs;
mod vaults;

pub use crash::{crash_note, forget_crash_note, keep_crash_notes, note_path};
pub use links::{is_web_link, open_in_text_editor, open_web_link};
pub use programs::{find_program, helper_program};
pub use vaults::{
    Mark, is_open, is_open_elsewhere, mark_open, mark_running, named_vaults, own_dir,
    start_with_vault, vault_folder, vault_in, vault_name, vaults_dir,
};

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// Directory name under the platform data directory.
pub const DATA_DIR_NAME: &str = "acorn-ssh";
/// `acorn-tui` kept its own vault here before both apps shared one.
const OLD_TUI_DIR_NAME: &str = "acorn";
const DB_FILE: &str = "vault.db";

/// Which conventions to follow. Separate from `cfg!(target_os)` so tests can
/// cover all three on one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Unix,
    MacOs,
    Windows,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Unix
        }
    }
}

fn non_empty(v: Option<OsString>) -> Option<PathBuf> {
    v.filter(|s| !s.is_empty()).map(PathBuf::from)
}

/// The user's home directory: `HOME` everywhere, then `USERPROFILE` on Windows
/// (where `HOME` is usually unset).
pub fn home_dir(platform: Platform, env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    non_empty(env("HOME")).or_else(|| match platform {
        Platform::Windows => non_empty(env("USERPROFILE")).or_else(|| {
            let drive = env("HOMEDRIVE")?;
            let path = env("HOMEPATH")?;
            let mut joined = drive;
            joined.push(path);
            non_empty(Some(joined))
        }),
        _ => None,
    })
}

/// Where the encrypted vault database lives.
///
/// 1. `ACORN_VAULT_DB` (explicit override, used by tests and portable installs)
/// 2. Windows: `%APPDATA%\acorn-ssh\vault.db`
/// 3. Unix and macOS: `$XDG_DATA_HOME/acorn-ssh/vault.db`, else
///    `~/.local/share/acorn-ssh/vault.db` (kept on macOS for existing installs)
///
/// Returns `None` instead of a relative path: an installed app's working
/// directory is often read-only, so we refuse to guess.
pub fn vault_db_path(
    platform: Platform,
    env: impl Fn(&str) -> Option<OsString> + Copy,
) -> Option<PathBuf> {
    if let Some(p) = non_empty(env("ACORN_VAULT_DB")) {
        return Some(p);
    }
    Some(data_dir(platform, env)?.join(DATA_DIR_NAME).join(DB_FILE))
}

fn data_dir(platform: Platform, env: impl Fn(&str) -> Option<OsString> + Copy) -> Option<PathBuf> {
    match platform {
        Platform::Windows => non_empty(env("APPDATA"))
            .or_else(|| non_empty(env("LOCALAPPDATA")))
            .or_else(|| home_dir(platform, env).map(|h| h.join("AppData").join("Roaming"))),
        Platform::Unix | Platform::MacOs => non_empty(env("XDG_DATA_HOME"))
            .or_else(|| home_dir(platform, env).map(|h| h.join(".local").join("share"))),
    }
}

/// Where settings a person may edit live: `$XDG_CONFIG_HOME/acorn-ssh`, else `~/.config/acorn-ssh`
/// (on macOS too, like other terminal programs), and `%APPDATA%\\acorn-ssh` on Windows.
fn config_dir_path(
    platform: Platform,
    env: impl Fn(&str) -> Option<OsString> + Copy,
) -> Option<PathBuf> {
    let base = match platform {
        Platform::Windows => data_dir(platform, env),
        Platform::Unix | Platform::MacOs => non_empty(env("XDG_CONFIG_HOME"))
            .or_else(|| home_dir(platform, env).map(|h| h.join(".config"))),
    };
    Some(base?.join(DATA_DIR_NAME))
}

/// The folder for settings on this computer.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    config_dir_path(Platform::current(), |k| std::env::var_os(k))
}

/// [`vault_db_path`] on this computer.
#[must_use]
pub fn vault_path() -> Option<PathBuf> {
    vault_db_path(Platform::current(), |k| std::env::var_os(k))
}

/// [`home_dir`] on this computer.
#[must_use]
pub fn home() -> Option<PathBuf> {
    home_dir(Platform::current(), |k| std::env::var_os(k))
}

/// A vault that an older `acorn-tui` made in its own folder, if there is one.
///
/// `None` when `ACORN_VAULT_DB` names the vault to use.
#[must_use]
pub fn old_tui_vault() -> Option<PathBuf> {
    old_tui_vault_path(Platform::current(), |k| std::env::var_os(k)).filter(|p| p.is_file())
}

fn old_tui_vault_path(
    platform: Platform,
    env: impl Fn(&str) -> Option<OsString> + Copy,
) -> Option<PathBuf> {
    if non_empty(env("ACORN_VAULT_DB")).is_some() {
        return None;
    }
    Some(
        data_dir(platform, env)?
            .join(OLD_TUI_DIR_NAME)
            .join(DB_FILE),
    )
}

/// Move a closed vault database. Never overwrites, and refuses while it is in use.
///
/// # Errors
/// `AlreadyExists` if `to` is taken, `ResourceBusy` if another program has the vault open, or
/// the error from the file system. The vault stays where it was in every case.
pub fn move_vault(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "there is already a vault in the new place",
        ));
    }
    // SQLite keeps recent changes in these until the last program closes the database.
    for suffix in ["-wal", "-shm"] {
        let mut side = from.as_os_str().to_owned();
        side.push(suffix);
        if Path::new(&side).exists() {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "the vault is open in another program",
            ));
        }
    }
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::rename(from, to)
}

/// Private folder for sockets, created if needed.
///
/// # Errors
/// If it can't be created or made private, for example because another user made it first.
pub fn runtime_dir() -> io::Result<PathBuf> {
    let base = non_empty(std::env::var_os("XDG_RUNTIME_DIR")).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("acorn");
    make_private_dir(&dir)?;
    Ok(dir)
}

/// What this computer calls itself, if it has a name of its own.
#[must_use]
pub fn computer_name() -> Option<&'static str> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let name = match Platform::current() {
            Platform::Windows => std::env::var("COMPUTERNAME").ok(),
            Platform::MacOs => {
                let mut ask = std::process::Command::new("/usr/sbin/scutil");
                let said = ask.args(["--get", "ComputerName"]).output().ok();
                said.and_then(|o| String::from_utf8(o.stdout).ok())
            }
            _ => std::fs::read_to_string("/proc/sys/kernel/hostname").ok(),
        };
        // A system without a name calls itself this.
        tidy_name(&name?).filter(|n| n != "localhost" && n != "(none)")
    })
    .as_deref()
}

fn tidy_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// A crash must not write passwords and keys to the disk. The kernel then leaves the memory out
/// of the core dump, here and in programs started from here. Call it before anything else.
///
/// # Errors
/// If the kernel doesn't have or allow it. Other systems have nothing like it.
pub fn no_memory_in_core_dumps() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    std::fs::write("/proc/self/coredump_filter", "0")?;
    Ok(())
}

/// Keep other users of this computer out of Acorn's own folder, also out of what is there already.
///
/// # Errors
/// If there is no home folder, the folder is a link, or its rights can't be set.
pub fn protect_data_dir() -> io::Result<()> {
    let base = data_dir(Platform::current(), |k| std::env::var_os(k))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home folder"))?;
    make_private_dir(&base.join(DATA_DIR_NAME))
}

/// Make a folder that only its owner can look into, or turn an existing one into that.
///
/// # Errors
/// If it is a link, or its rights can't be set.
pub fn make_private_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::symlink_metadata(dir)?.is_symlink() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the folder is a link",
            ));
        }
        // Only the owner may do this, so it fails on a folder someone else made.
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + Copy + use<> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let leaked: &'static HashMap<String, String> = Box::leak(Box::new(map));
        move |k: &str| leaked.get(k).map(OsString::from)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_core_dump_holds_no_memory() {
        no_memory_in_core_dumps().unwrap();
        let filter = std::fs::read_to_string("/proc/self/coredump_filter").unwrap();
        assert_eq!(filter.trim(), "00000000");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_others_could_read_is_closed() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("acorn-private-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        make_private_dir(&dir).unwrap();
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn override_wins_on_every_platform() {
        let env = env_of(&[("ACORN_VAULT_DB", "/tmp/v.db"), ("HOME", "/home/a")]);
        for p in [Platform::Unix, Platform::MacOs, Platform::Windows] {
            assert_eq!(vault_db_path(p, env), Some(PathBuf::from("/tmp/v.db")));
        }
    }

    #[test]
    fn unix_prefers_xdg_then_home() {
        let xdg = env_of(&[("XDG_DATA_HOME", "/x"), ("HOME", "/home/a")]);
        assert_eq!(
            vault_db_path(Platform::Unix, xdg),
            Some(PathBuf::from("/x").join("acorn-ssh").join("vault.db"))
        );
        let home = env_of(&[("HOME", "/home/a")]);
        assert_eq!(
            vault_db_path(Platform::Unix, home),
            Some(
                PathBuf::from("/home/a/.local/share")
                    .join("acorn-ssh")
                    .join("vault.db")
            )
        );
    }

    #[test]
    fn windows_uses_appdata_when_home_is_unset() {
        // Regression: previously fell back to a relative "vault.db" in the
        // working directory, which is read-only for an installed app.
        let env = env_of(&[
            ("APPDATA", r"C:\Users\a\AppData\Roaming"),
            ("USERPROFILE", r"C:\Users\a"),
        ]);
        assert_eq!(
            vault_db_path(Platform::Windows, env),
            Some(
                PathBuf::from(r"C:\Users\a\AppData\Roaming")
                    .join("acorn-ssh")
                    .join("vault.db")
            )
        );
    }

    #[test]
    fn windows_home_falls_back_to_userprofile_and_homedrive() {
        let up = env_of(&[("USERPROFILE", r"C:\Users\a")]);
        assert_eq!(
            home_dir(Platform::Windows, up),
            Some(PathBuf::from(r"C:\Users\a"))
        );
        let hd = env_of(&[("HOMEDRIVE", "C:"), ("HOMEPATH", r"\Users\b")]);
        assert_eq!(
            home_dir(Platform::Windows, hd),
            Some(PathBuf::from(r"C:\Users\b"))
        );
        // USERPROFILE is a Windows convention only.
        assert_eq!(home_dir(Platform::Unix, up), None);
    }

    #[test]
    fn settings_live_where_other_terminal_programs_keep_theirs() {
        let home = env_of(&[("HOME", "/home/a")]);
        for platform in [Platform::Unix, Platform::MacOs] {
            assert_eq!(
                config_dir_path(platform, home),
                Some(PathBuf::from("/home/a/.config/acorn-ssh"))
            );
        }
        let xdg = env_of(&[("XDG_CONFIG_HOME", "/c"), ("HOME", "/home/a")]);
        assert_eq!(
            config_dir_path(Platform::Unix, xdg),
            Some(PathBuf::from("/c/acorn-ssh"))
        );
        assert_eq!(config_dir_path(Platform::Unix, env_of(&[])), None);
    }

    #[test]
    fn empty_values_are_ignored_and_nothing_means_none() {
        let env = env_of(&[("ACORN_VAULT_DB", ""), ("HOME", "")]);
        assert_eq!(vault_db_path(Platform::Unix, env), None);
        assert_eq!(vault_db_path(Platform::Windows, env_of(&[])), None);
    }

    #[test]
    fn the_old_terminal_app_vault_is_found_next_to_the_shared_one() {
        let env = env_of(&[("HOME", "/home/a")]);
        assert_eq!(
            old_tui_vault_path(Platform::Unix, env),
            Some(PathBuf::from("/home/a/.local/share/acorn/vault.db"))
        );
        let chosen = env_of(&[("HOME", "/home/a"), ("ACORN_VAULT_DB", "/v.db")]);
        assert_eq!(old_tui_vault_path(Platform::Unix, chosen), None);
    }

    #[test]
    fn moving_a_vault_never_overwrites_or_takes_an_open_one() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.db"), dir.path().join("new/b.db"));
        std::fs::write(&from, "vault").unwrap();

        std::fs::write(dir.path().join("a.db-wal"), "").unwrap();
        assert!(move_vault(&from, &to).is_err());
        std::fs::remove_file(dir.path().join("a.db-wal")).unwrap();

        move_vault(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "vault");

        std::fs::write(&from, "other").unwrap();
        assert!(move_vault(&from, &to).is_err());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "vault");
    }

    #[cfg(unix)]
    #[test]
    fn the_runtime_folder_is_private_and_never_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        make_private_dir(&run).unwrap();
        let mode = std::fs::metadata(&run).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);

        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&run, &link).unwrap();
        assert!(make_private_dir(&link).is_err());
    }
}
