//! More vaults beside the usual one, each in a folder of its own: `vaults/work/vault.db`.

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{DB_FILE, Platform, data_dir};

const MAX_NAME: usize = 40;
/// Windows opens devices under these names, whatever the folder.
const RESERVED: &[&str] = &["con", "prn", "aux", "nul"];

/// The name of a vault as a folder can have it everywhere, or why it can't.
///
/// # Errors
/// What is wrong with it, as a sentence for the user.
pub fn vault_name(typed: &str) -> Result<String, String> {
    let name = typed.trim();
    let fits = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
    if name.is_empty() {
        return Err("Give the vault a name.".to_owned());
    }
    if name.chars().count() > MAX_NAME {
        return Err(format!("A name can have {MAX_NAME} characters at most."));
    }
    let small = name.to_lowercase();
    let device = RESERVED.contains(&small.as_str())
        || ["com", "lpt"].iter().any(|d| {
            small
                .strip_prefix(d)
                .is_some_and(|n| n.chars().count() == 1)
        });
    if device || !name.starts_with(char::is_alphanumeric) || !name.chars().all(fits) {
        return Err(
            "Use letters, digits, spaces, - and _ in the name, and begin with a letter or digit."
                .to_owned(),
        );
    }
    Ok(name.to_owned())
}

/// The folder with all vaults that have a name.
#[must_use]
pub fn vaults_dir() -> Option<PathBuf> {
    Some(own_dir()?.join("vaults"))
}

/// Where Acorn keeps the usual vault, the ones with a name, and what belongs to them.
#[must_use]
pub fn own_dir() -> Option<PathBuf> {
    let base = data_dir(Platform::current(), |k| std::env::var_os(k))?;
    Some(base.join(crate::DATA_DIR_NAME))
}

/// Folder of the vault `name` in `vaults`. An existing one is found in any case, since `Work` and
/// `work` are the same folder on Windows and macOS.
///
/// # Errors
/// See [`vault_name`].
pub fn vault_folder(vaults: &Path, name: &str) -> Result<PathBuf, String> {
    let name = vault_name(name)?;
    let same = vault_folders(vaults)
        .into_iter()
        .find(|n| n.to_lowercase() == name.to_lowercase());
    Ok(vaults.join(same.unwrap_or(name)))
}

/// The database in a vault's folder.
#[must_use]
pub fn vault_in(folder: &Path) -> PathBuf {
    folder.join(DB_FILE)
}

/// Names of the vaults in `vaults` that exist, sorted.
#[must_use]
pub fn named_vaults(vaults: &Path) -> Vec<String> {
    let mut names = vault_folders(vaults);
    names.retain(|n| vault_in(&vaults.join(n)).is_file());
    names
}

/// Also the folders where no vault was made yet.
fn vault_folders(vaults: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(vaults)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| vault_name(n).as_ref() == Ok(n))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Says that a vault is open, until it is dropped.
#[derive(Debug)]
pub struct Mark(File);

impl Drop for Mark {
    fn drop(&mut self) {
        // Closing the file isn't enough: a program that another thread starts right now has a copy
        // of it for a moment, and the lock lives as long as the last copy.
        let _ = self.0.unlock();
    }
}

/// Say that a program has the vault at `database` open, for as long as the result lives. Several
/// can. The system ends it with the program, also after a crash.
///
/// # Errors
/// If the file beside the vault can't be made or locked.
pub fn mark_open(database: &Path) -> io::Result<Mark> {
    if let Some(folder) = database.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(mark_of(database))?;
    // Never waiting: who holds it alone is asking for a moment, or wants to stop us.
    for _ in 0..50 {
        match file.try_lock_shared() {
            Ok(()) => return Ok(Mark(file)),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(io::ErrorKind::WouldBlock.into())
}

/// Whether some program has the vault at `database` open.
#[must_use]
pub fn is_open(database: &Path) -> bool {
    File::options()
        .read(true)
        .write(true)
        .open(mark_of(database))
        .is_ok_and(|file| match file.try_lock() {
            Ok(()) => {
                drop(Mark(file));
                false
            }
            Err(error) => matches!(error, TryLockError::WouldBlock),
        })
}

/// Say that this program runs, whatever vault it has open. An update must not pull it away.
///
/// # Errors
/// As [`mark_open`], or if there is no folder for Acorn's data.
pub fn mark_running() -> io::Result<Mark> {
    mark_open(&running_in(|k| std::env::var_os(k)).ok_or(io::ErrorKind::NotFound)?)
}

/// The same place for every vault: `ACORN_VAULT_DB` can name one on a stick, and an Acorn with
/// that one runs all the same.
fn running_in(env: impl Fn(&str) -> Option<std::ffi::OsString> + Copy) -> Option<PathBuf> {
    let data = data_dir(Platform::current(), env)?;
    Some(data.join(crate::DATA_DIR_NAME).join("acorn"))
}

/// Whether another program shares the mark `own`, from [`mark_open`] or [`mark_running`]. Lets go
/// of it for a moment, because nobody can count who shares one. Two that ask within that moment
/// both hear "no".
#[must_use]
pub fn is_open_elsewhere(Mark(own): &Mark) -> bool {
    let _ = own.unlock();
    let others = matches!(own.try_lock(), Err(TryLockError::WouldBlock));
    if !others {
        let _ = own.unlock();
    }
    let _ = own.lock_shared();
    others
}

fn mark_of(database: &Path) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(".open");
    name.into()
}

/// Start this program once more, by itself, for the vault `name`, or for the usual one.
///
/// # Errors
/// If the program can't be found or started.
pub fn start_with_vault(name: Option<&str>) -> io::Result<()> {
    let own = std::env::current_exe()?;
    // An AppImage unpacks into a folder that is gone when the first Acorn ends.
    let program = std::env::var_os("APPDIR")
        .filter(|dir| !dir.is_empty() && own.starts_with(dir))
        .and_then(|_| std::env::var_os("APPIMAGE"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(own);
    let mut command = std::process::Command::new(program);
    if let Some(name) = name {
        command.args(["--vault", name]);
    }
    let mut child = command.stdin(std::process::Stdio::null()).spawn()?;
    // Nobody else waits for it.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_open_vault_is_seen_until_the_last_one_closes_it() {
        let dir = std::env::temp_dir().join(format!("acorn-open-{}", std::process::id()));
        let database = dir.join("vault.db");
        assert!(!is_open(&database));
        let one = mark_open(&database).unwrap();
        let two = mark_open(&database).unwrap();
        assert!(is_open(&database));
        assert!(is_open_elsewhere(&one) && is_open_elsewhere(&two));
        drop(one);
        assert!(is_open(&database));
        assert!(!is_open_elsewhere(&two));
        assert!(is_open(&database), "it is marked again afterwards");
        drop(two);
        assert!(!is_open(&database));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The test above failed by chance, when another one started a program at the same moment.
    #[test]
    fn a_program_that_starts_meanwhile_does_not_keep_the_vault_open() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("vault.db");
        let mark = mark_open(&database).unwrap();
        // What a started program has until it runs its own code.
        let _copy = mark.0.try_clone().unwrap();
        drop(mark);
        assert!(!is_open(&database));
    }

    #[test]
    fn a_program_runs_whatever_vault_it_has_open() {
        let with = |vault: Option<&'static str>| {
            running_in(move |k| match k {
                "ACORN_VAULT_DB" => vault.map(Into::into),
                "HOME" | "APPDATA" => Some("/home/me".into()),
                _ => None,
            })
        };
        assert!(with(None).is_some());
        assert_eq!(with(None), with(Some("/media/stick/work.db")));
    }

    #[test]
    fn a_mark_that_somebody_holds_alone_does_not_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("vault.db");
        drop(mark_open(&database).unwrap());
        let other = File::open(mark_of(&database)).unwrap();
        other.lock().unwrap();
        assert!(mark_open(&database).is_err());
    }

    #[test]
    fn a_name_is_a_folder_on_every_system_and_never_a_path() {
        for good in [
            "work",
            " Work 2 ",
            "home-lab_1",
            "\u{639}\u{645}\u{644}",
            "console",
        ] {
            assert_eq!(vault_name(good).unwrap(), good.trim());
        }
        for bad in [
            "", "  ", ".", "..", "../x", "a/b", "a\\b", "c:", "-x", "--help", "a.db", "CON",
            "com1", "a\nb", "a\0b",
        ] {
            assert!(vault_name(bad).is_err(), "{bad:?}");
        }
        assert!(vault_name(&"a".repeat(41)).is_err());
    }

    #[test]
    fn finds_the_vaults_that_exist() {
        let dir = tempfile::tempdir().unwrap();
        assert!(named_vaults(dir.path()).is_empty());
        for name in ["zoo", "Work", "empty", "not.one"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        for name in ["zoo", "Work", "not.one"] {
            std::fs::write(vault_in(&dir.path().join(name)), "").unwrap();
        }
        assert_eq!(named_vaults(dir.path()), ["Work", "zoo"]);
        let folder = |n| vault_folder(dir.path(), n).unwrap();
        assert_eq!(folder("work"), dir.path().join("Work"));
        assert_eq!(folder("new"), dir.path().join("new"));
        assert!(vault_folder(dir.path(), "../new").is_err());
    }
}
