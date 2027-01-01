//! A note about a crash, on this computer only, for the user to read and perhaps send.
//!
//! It says where in Acorn's code it happened, never what the message was: that could hold the name
//! of a server, a path or a piece of data. Nothing here may panic, lock or need the rest of Acorn.

use std::fmt::Write as _;
use std::io::{self, Read as _, Write as _};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{DATA_DIR_NAME, Platform, data_dir, make_private_dir};

/// The first is usually the cause. What follows is mostly "the lock is poisoned".
const MOST_PLACES: usize = 5;
/// Nothing that Acorn writes is longer.
const LONGEST: u64 = 4096;

/// From now on a crash leaves a note, and only its place on standard error. `app` is part of the
/// file's name. `restore` brings back what the program changed, such as the terminal.
///
/// Debug builds still print the whole message.
pub fn keep_crash_notes(app: &'static str, version: &str, restore: fn()) {
    install(
        note_path(app),
        head(app, version),
        restore,
        cfg!(debug_assertions),
    );
}

/// The note of the last crash of this program, if there is one.
#[must_use]
pub fn crash_note(app: &str) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(note_path(app)?)
        .ok()?
        .take(LONGEST)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// Delete the note.
///
/// # Errors
/// If it is there and can't be deleted.
pub fn forget_crash_note(app: &str) -> io::Result<()> {
    match note_path(app).map(std::fs::remove_file) {
        Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Where the note of this program is.
#[must_use]
pub fn note_path(app: &str) -> Option<PathBuf> {
    let base = data_dir(Platform::current(), |k| std::env::var_os(k))?;
    Some(base.join(DATA_DIR_NAME).join(format!("crash-{app}.txt")))
}

fn install(path: Option<PathBuf>, head: String, restore: fn(), whole_message: bool) {
    static PLACES: AtomicUsize = AtomicUsize::new(0);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info: &PanicHookInfo<'_>| {
        restore();
        let place = info.location().map_or_else(
            || "an unknown place".to_owned(),
            |l| format!("{}:{}", short_source(l.file()), l.line()),
        );
        if whole_message {
            usual(info);
        } else {
            let _ = writeln!(io::stderr(), "Acorn crashed at {place}");
        }
        let nth = PLACES.fetch_add(1, Ordering::Relaxed);
        if nth < MOST_PLACES
            && let Some(path) = &path
        {
            let line = format!("{}  {place}\n", utc(SystemTime::now()));
            let _ = add(path, if nth == 0 { Some(&head) } else { None }, &line);
        }
    }));
}

/// Write a line, in a new file if it is the first. Never through a link.
fn add(path: &Path, head: Option<&str>, line: &str) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    if let Some(head) = head {
        if let Some(dir) = path.parent() {
            make_private_dir(dir)?;
        }
        if std::fs::symlink_metadata(path).is_ok_and(|m| !m.is_file()) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let _ = std::fs::remove_file(path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.write(true).create_new(true).open(path)?;
        file.write_all(format!("{head}{line}").as_bytes())
    } else {
        options.append(true).open(path)?.write_all(line.as_bytes())
    }
}

fn head(app: &str, version: &str) -> String {
    let mut text = format!(
        "Acorn {version} ({app})\nSystem: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    if let Some(name) = std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|t| distribution(&t))
    {
        let _ = write!(text, ", {name}");
    }
    text.push('\n');
    text
}

/// `fedora 44` from the text of `/etc/os-release`.
fn distribution(os_release: &str) -> Option<String> {
    let value = |key: &str| {
        os_release.lines().find_map(|l| {
            let v = l.strip_prefix(key)?.strip_prefix('=')?.trim_matches('"');
            let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
            (!v.is_empty() && v.len() <= 32 && v.chars().all(plain)).then(|| v.to_owned())
        })
    };
    let id = value("ID")?;
    Some(match value("VERSION_ID") {
        Some(version) => format!("{id} {version}"),
        None => id,
    })
}

/// The part of a source path that says nothing about the computer Acorn was built on. Code of
/// others has the home folder of whoever built it in front.
fn short_source(file: &str) -> String {
    let file = file.replace('\\', "/");
    if let Some((_, rest)) = file.split_once("/registry/src/")
        && let Some((_, inside)) = rest.split_once('/')
    {
        return inside.to_owned();
    }
    if let Some(rest) = file.strip_prefix("/rustc/")
        && let Some((_, inside)) = rest.split_once('/')
    {
        return inside.to_owned();
    }
    for own in ["crates/", "apps/"] {
        if file.starts_with(own) {
            return file;
        }
        if let Some(at) = file.rfind(&format!("/{own}")) {
            return file[at + 1..].to_owned();
        }
    }
    let mut last: Vec<&str> = file.rsplit('/').take(2).collect();
    last.reverse();
    last.join("/")
}

/// `2027-01-01 14:02 UTC`.
fn utc(now: SystemTime) -> String {
    let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
    // Days to a date: http://howardhinnant.github.io/date_algorithms.html#civil_from_days
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::Duration;

    const CHILD: &str = "ACORN_TEST_CRASH_NOTE";

    /// Run by the test below in a process of its own, because a hook is for the whole process.
    #[test]
    fn child() {
        let Some(path) = std::env::var_os(CHILD) else {
            return;
        };
        install(
            Some(PathBuf::from(path)),
            head("tui", "9.9.9"),
            || {
                let _ = writeln!(io::stderr(), "terminal restored");
            },
            false,
        );
        for _ in 0..7 {
            let _ = std::panic::catch_unwind(|| panic!("hunter2 at db.example.com"));
        }
    }

    fn crash(path: &Path) -> String {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash::tests::child", "--nocapture"])
            .env(CHILD, path)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    #[test]
    fn a_crash_leaves_its_place_and_nothing_of_the_message() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("acorn-ssh").join("crash-tui.txt");
        let said = crash(&path);
        let note = std::fs::read_to_string(&path).unwrap();
        for text in [&said, &note] {
            assert!(!text.contains("hunter2"), "{text}");
            assert!(!text.contains("example"), "{text}");
            assert!(
                text.contains("crates/core-platform/src/crash.rs:"),
                "{text}"
            );
        }
        assert!(said.contains("terminal restored"));
        assert!(note.starts_with("Acorn 9.9.9 (tui)\nSystem: "), "{note}");
        assert_eq!(note.lines().count(), 2 + MOST_PLACES);

        // The next start writes over it.
        crash(&path);
        let again = std::fs::read_to_string(&path).unwrap();
        assert_eq!(again.lines().count(), 2 + MOST_PLACES);
    }

    #[cfg(unix)]
    #[test]
    fn the_note_is_private_and_never_goes_through_a_link() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crash-desktop.txt");
        add(&path, Some("head\n"), "one\n").unwrap();
        add(&path, None, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "head\none\ntwo\n");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        let other = dir.path().join("other");
        std::fs::write(&other, "mine").unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&other, &path).unwrap();
        assert!(add(&path, Some("head\n"), "one\n").is_err());
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "mine");
    }

    #[test]
    fn source_paths_say_nothing_about_the_computer_they_were_built_on() {
        for (full, short) in [
            (
                "/home/me/.cargo/registry/src/index.crates.io-1949cf/russh-0.67.1/src/lib.rs",
                "russh-0.67.1/src/lib.rs",
            ),
            (
                r"C:\Users\me\.cargo\registry\src\index.crates.io-1949cf\russh-0.67.1\src\lib.rs",
                "russh-0.67.1/src/lib.rs",
            ),
            (
                "/rustc/0a1b2c/library/core/src/option.rs",
                "library/core/src/option.rs",
            ),
            (
                "crates/core-ssh/src/session.rs",
                "crates/core-ssh/src/session.rs",
            ),
            (
                "/home/me/acorn/apps/tui/src/main.rs",
                "apps/tui/src/main.rs",
            ),
            ("/home/me/secret/src/lib.rs", "src/lib.rs"),
            ("src/lib.rs", "src/lib.rs"),
        ] {
            assert_eq!(short_source(full), short);
        }
    }

    #[test]
    fn the_time_is_in_utc() {
        let at = |s| utc(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01 00:00 UTC");
        assert_eq!(at(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(at(1_798_812_120), "2027-01-01 14:02 UTC");
    }

    #[test]
    fn a_distribution_is_named_only_by_plain_words() {
        let fedora = "NAME=\"Fedora Linux\"\nID=fedora\nVERSION_ID=\"44\"\n";
        assert_eq!(distribution(fedora).as_deref(), Some("fedora 44"));
        assert_eq!(distribution("ID=arch\n").as_deref(), Some("arch"));
        assert_eq!(distribution("ID=\"my pc\"\n"), None);
    }
}
