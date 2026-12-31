//! Filesystem abstraction for reading OpenSSH config files and expanding `Include` globs.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use crate::pattern::wildcard_match;

/// Read-only filesystem interface used by [`crate::load`] to read config files
/// and expand `Include` directives.
///
/// Use [`StdConfigFs`] for real disk access or [`MemoryFs`] for deterministic tests.
pub trait ConfigFs {
    /// Read up to `max_bytes + 1` bytes from `path`.
    ///
    /// Reading at most `max_bytes + 1` allows the caller to detect oversized files
    /// without allocating unbounded memory.
    ///
    /// # Errors
    /// Returns an I/O error if the file cannot be opened or read.
    fn read(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>>;

    /// List direct child entry paths of `dir` (sorted deterministically).
    ///
    /// # Errors
    /// Returns an I/O error if `dir` does not exist or cannot be read.
    fn list_dir(&self, dir: &Path) -> io::Result<Vec<PathBuf>>;

    /// Returns `true` if `path` exists and is a regular file (or symlink to one).
    fn is_file(&self, path: &Path) -> bool;

    /// Return a canonical or normalized key for `path`, used for `Include` cycle detection.
    fn canonicalize(&self, path: &Path) -> PathBuf {
        normalize_path(path)
    }
}

/// Real filesystem implementation backed by [`std::fs`].
#[derive(Clone, Copy, Debug, Default)]
pub struct StdConfigFs;

impl ConfigFs for StdConfigFs {
    fn read(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        let file = File::open(path)?;
        let limit = u64::try_from(max_bytes.saturating_add(1)).unwrap_or(u64::MAX);
        let mut buf = Vec::new();
        file.take(limit).read_to_end(&mut buf)?;
        Ok(buf)
    }

    fn list_dir(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir)? {
            entries.push(entry?.path());
        }
        entries.sort();
        Ok(entries)
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn canonicalize(&self, path: &Path) -> PathBuf {
        fs::canonicalize(path).unwrap_or_else(|_| normalize_path(path))
    }
}

/// In-memory [`ConfigFs`] implementation for tests and sandboxed imports.
#[derive(Clone, Debug, Default)]
pub struct MemoryFs {
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl MemoryFs {
    /// Create an empty in-memory filesystem.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or overwrite a file at `path` with raw `content`.
    pub fn insert(&mut self, path: impl Into<PathBuf>, content: impl Into<Vec<u8>>) {
        let norm = normalize_path(&path.into());
        self.files.insert(norm, content.into());
    }
}

impl ConfigFs for MemoryFs {
    fn read(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        let norm = normalize_path(path);
        let Some(bytes) = self.files.get(&norm) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "file not found"));
        };
        let take = bytes.len().min(max_bytes.saturating_add(1));
        Ok(bytes[..take].to_vec())
    }

    fn list_dir(&self, dir: &Path) -> io::Result<Vec<PathBuf>> {
        let norm_dir = normalize_path(dir);
        let mut children = BTreeSet::new();
        let mut dir_exists = false;

        for file_path in self.files.keys() {
            if let Ok(rel) = file_path.strip_prefix(&norm_dir) {
                dir_exists = true;
                if let Some(first) = rel.components().next() {
                    children.insert(norm_dir.join(first.as_os_str()));
                }
            }
        }

        if !dir_exists {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "directory not found",
            ));
        }
        Ok(children.into_iter().collect())
    }

    fn is_file(&self, path: &Path) -> bool {
        self.files.contains_key(&normalize_path(path))
    }
}

/// Lexically normalize `.` and `..` components without touching the filesystem.
#[must_use]
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// Expand leading `~` or `~/` relative to `home_dir` if provided.
#[must_use]
pub(crate) fn expand_tilde(raw: &str, home_dir: Option<&Path>) -> PathBuf {
    if let Some(home) = home_dir {
        if raw == "~" {
            return home.to_path_buf();
        }
        if let Some(rest) = raw.strip_prefix("~/") {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}

/// Resolve an `Include` pattern (supporting `~`, relative paths against `ssh_dir`,
/// absolute paths, and `*`/`?` globs) into a sorted list of matching file paths.
#[must_use]
pub(crate) fn expand_include_pattern(
    raw_pattern: &str,
    ssh_dir: &Path,
    home_dir: Option<&Path>,
    fs: &dyn ConfigFs,
    max_candidates: usize,
) -> Vec<PathBuf> {
    let expanded = expand_tilde(raw_pattern, home_dir);
    let full = if expanded.is_absolute() {
        expanded
    } else {
        ssh_dir.join(expanded)
    };

    let has_glob = full
        .to_str()
        .is_some_and(|s| s.contains('*') || s.contains('?'));

    if !has_glob {
        return if fs.is_file(&full) {
            vec![full]
        } else {
            Vec::new()
        };
    }

    let mut candidates: Vec<PathBuf> = vec![PathBuf::new()];
    let limit = max_candidates.max(1);

    for comp in full.components() {
        match comp {
            Component::Prefix(p) => {
                for c in &mut candidates {
                    c.push(p.as_os_str());
                }
            }
            Component::RootDir => {
                for c in &mut candidates {
                    c.push(comp.as_os_str());
                }
            }
            Component::CurDir => {}
            Component::ParentDir => {
                for c in &mut candidates {
                    c.push("..");
                }
            }
            Component::Normal(seg) => {
                let seg_str = seg.to_string_lossy();
                if seg_str.contains('*') || seg_str.contains('?') {
                    let mut next = Vec::new();
                    for dir in &candidates {
                        let search_dir = if dir.as_os_str().is_empty() {
                            Path::new(".")
                        } else {
                            dir.as_path()
                        };
                        if let Ok(entries) = fs.list_dir(search_dir) {
                            for entry in entries {
                                if let Some(name) = entry.file_name().and_then(|n| n.to_str())
                                    && wildcard_match(&seg_str, name)
                                {
                                    next.push(entry);
                                    if next.len() >= limit {
                                        break;
                                    }
                                }
                            }
                        }
                        if next.len() >= limit {
                            break;
                        }
                    }
                    candidates = next;
                } else {
                    for c in &mut candidates {
                        c.push(seg);
                    }
                }
            }
        }
        if candidates.is_empty() {
            break;
        }
    }

    let mut result: Vec<PathBuf> = candidates.into_iter().filter(|p| fs.is_file(p)).collect();
    result.sort();
    result.dedup();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_fs_glob_expansion() {
        let mut fs = MemoryFs::new();
        fs.insert("/home/u/.ssh/conf.d/01-a.conf", "Host a\n");
        fs.insert("/home/u/.ssh/conf.d/02-b.conf", "Host b\n");
        fs.insert("/home/u/.ssh/conf.d/readme.txt", "ignored\n");
        fs.insert("/etc/ssh/extra.conf", "Host e\n");

        let ssh_dir = Path::new("/home/u/.ssh");
        let home = Path::new("/home/u");

        let matches = expand_include_pattern("conf.d/*.conf", ssh_dir, Some(home), &fs, 256);
        assert_eq!(
            matches,
            vec![
                PathBuf::from("/home/u/.ssh/conf.d/01-a.conf"),
                PathBuf::from("/home/u/.ssh/conf.d/02-b.conf"),
            ]
        );

        let abs = expand_include_pattern("/etc/ssh/extra.conf", ssh_dir, Some(home), &fs, 256);
        assert_eq!(abs, vec![PathBuf::from("/etc/ssh/extra.conf")]);

        let tilde =
            expand_include_pattern("~/.ssh/conf.d/0?-?.conf", ssh_dir, Some(home), &fs, 256);
        assert_eq!(tilde.len(), 2);

        let none = expand_include_pattern("missing/*.conf", ssh_dir, Some(home), &fs, 256);
        assert!(none.is_empty());
    }
}
