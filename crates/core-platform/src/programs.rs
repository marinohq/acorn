//! Finding other programs on this computer.

use std::path::{Path, PathBuf};

/// Full path of a program on `PATH`. On Windows, `wezterm` also finds `wezterm.exe`.
#[must_use]
pub fn find_program(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    find_in(std::env::split_paths(&paths), name, cfg!(windows))
}

/// A program shipped next to the running one, such as `acorn-tui` beside the desktop app.
/// Falls back to `PATH`.
#[must_use]
pub fn helper_program(name: &str) -> Option<PathBuf> {
    let own_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    find_in(own_dir.into_iter(), name, cfg!(windows)).or_else(|| find_program(name))
}

fn find_in(dirs: impl Iterator<Item = PathBuf>, name: &str, windows: bool) -> Option<PathBuf> {
    dirs.filter(|dir| dir.is_absolute()).find_map(|dir| {
        let file = if windows {
            format!("{name}.exe")
        } else {
            name.to_owned()
        };
        Some(dir.join(file)).filter(|p| is_program(p))
    })
}

fn is_program(path: &Path) -> bool {
    // `wt.exe` is an app alias: a link that can be started but not always followed.
    #[cfg(windows)]
    return std::fs::symlink_metadata(path).is_ok_and(|m| !m.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn finds_exe_files_on_windows_and_only_runnable_files_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let add = |name: &str, mode| {
            let p = dir.path().join(name);
            std::fs::write(&p, "").unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p
        };
        let exe = add("wezterm.exe", 0o755);
        let kitty = add("kitty", 0o755);
        add("notes", 0o644);
        let find = |name, windows| find_in([dir.path().to_path_buf()].into_iter(), name, windows);

        // Regression: `wezterm` was never found on Windows.
        assert_eq!(find("wezterm", true), Some(exe));
        assert_eq!(find("wezterm", false), None);
        assert_eq!(find("kitty", false), Some(kitty));
        assert_eq!(find("notes", false), None);
        assert_eq!(
            find_in([PathBuf::from(".")].into_iter(), "kitty", false),
            None
        );
    }
}
