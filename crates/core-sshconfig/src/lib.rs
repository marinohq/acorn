//! Read-only OpenSSH client configuration (`ssh_config(5)`) importer.
//!
//! Parses OpenSSH client configs with bounded input sizes, `Include` glob and cycle
//! handling, `Match`-block skipping, and OpenSSH first-obtained-wins resolution.
//!
//! # Example
//! ```
//! use core_sshconfig::{ParseOptions, parse_str};
//!
//! let cfg = "\
//! Host web
//!     HostName 10.0.1.5
//!     User deploy
//!     Port 2222
//! ";
//! let result = parse_str(cfg, &ParseOptions::default()).resolve_all();
//! assert_eq!(result.hosts.len(), 1);
//! assert_eq!(result.hosts[0].hostname, "10.0.1.5");
//! ```

mod domain;
mod export;
mod fs;
mod others;
mod parser;
mod pattern;
mod plan;
mod resolve;

use std::io;
use std::path::{Path, PathBuf};

use core_domain::ValidationError;
use thiserror::Error;

pub use domain::DomainImport;
pub use export::export_ssh_config;
pub use fs::{ConfigFs, MemoryFs, StdConfigFs};
pub use others::{OtherApp, only_new, read_other_app};
pub use plan::{ImportPlan, KeyFileUse, plan_import};

/// Default maximum bytes read per config file (1 MiB).
pub const DEFAULT_MAX_FILE_BYTES: usize = 1024 * 1024;
/// Default maximum lines parsed per config file.
pub const DEFAULT_MAX_LINES: usize = 10_000;
/// Default maximum `Include` nesting depth.
pub const DEFAULT_MAX_INCLUDE_DEPTH: usize = 16;
/// Default maximum total files read during a single [`load`].
pub const DEFAULT_MAX_FILES: usize = 256;

/// Options controlling path expansion and parser resource bounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseOptions {
    /// Home directory used to expand `~` and `%d` tokens.
    pub home_dir: Option<PathBuf>,
    /// Base directory for relative `Include` paths. Defaults to `home_dir/.ssh`
    /// when `home_dir` is set, or the root config file's parent directory otherwise.
    pub ssh_dir: Option<PathBuf>,
    /// Local username used to expand `%u` (and fallback `%r`) tokens in `IdentityFile`.
    pub local_user: Option<String>,
    /// Maximum size of any single config file in bytes (default: 1 MiB).
    pub max_file_bytes: usize,
    /// Maximum number of lines parsed per file (default: 10,000).
    pub max_lines: usize,
    /// Maximum `Include` nesting depth (default: 16).
    pub max_include_depth: usize,
    /// Maximum total number of files read in one [`load`] call (default: 256).
    pub max_files: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            home_dir: None,
            ssh_dir: None,
            local_user: None,
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_lines: DEFAULT_MAX_LINES,
            max_include_depth: DEFAULT_MAX_INCLUDE_DEPTH,
            max_files: DEFAULT_MAX_FILES,
        }
    }
}

/// Fatal error returned by [`load`] when the root config file cannot be read.
#[derive(Debug, Error)]
pub enum ImportError {
    /// Failed to open or read the root configuration file.
    #[error("failed to read ssh config {path}: {source}")]
    Io {
        /// Path of the root config file.
        path: PathBuf,
        /// Underlying I/O error.
        #[source]
        source: io::Error,
    },
}

/// A non-fatal diagnostic produced while parsing, loading, or converting a config.
///
/// Warnings never contain directive values or secret material — only file paths,
/// line numbers, keyword names, and structured error categories.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// Path of the file where the warning occurred (or `<memory>` for [`parse_str`]).
    pub file: PathBuf,
    /// 1-based line number (or `0` for file-level warnings such as [`WarningKind::FileTooLarge`]).
    pub line: usize,
    /// Structured warning category.
    pub kind: WarningKind,
}

/// Structured category for a [`Warning`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WarningKind {
    /// An unrecognized or unsupported `ssh_config(5)` directive (keyword name only).
    UnsupportedDirective {
        /// Directive keyword as written in the config file.
        keyword: String,
    },
    /// A `Match` block was encountered and skipped until the next `Host` or `Match`.
    UnsupportedMatchBlock,
    /// A supported directive had a missing or syntactically invalid value.
    InvalidValue {
        /// Canonical name of the directive.
        keyword: String,
    },
    /// A line had invalid syntax (for example, an unclosed double quote).
    MalformedLine,
    /// A line contained invalid UTF-8 bytes and was skipped.
    InvalidUtf8,
    /// An `Include` directive formed a cycle and was skipped.
    IncludeCycle,
    /// An `Include` directive exceeded [`ParseOptions::max_include_depth`].
    IncludeDepthExceeded,
    /// Total files read exceeded [`ParseOptions::max_files`].
    FileLimitExceeded,
    /// A file exceeded [`ParseOptions::max_file_bytes`] and was skipped.
    FileTooLarge,
    /// A file exceeded [`ParseOptions::max_lines`]; remaining lines were skipped.
    LineLimitExceeded,
    /// An included file could not be read (or `Include` was used with [`parse_str`]).
    IncludeReadFailed,
    /// A host was left out because its `ProxyJump` could not be linked.
    UnusableProxyJump {
        /// Alias of the host that was left out.
        alias: String,
    },
    /// A resolved host failed [`core_domain`] validation during [`ImportResult::to_domain`].
    InvalidDomainHost {
        /// Domain validation error (secret-free).
        error: ValidationError,
    },
}

impl std::fmt::Display for WarningKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedDirective { keyword } => write!(f, "{keyword} is not supported"),
            Self::UnsupportedMatchBlock => f.write_str("Match blocks are not supported"),
            Self::InvalidValue { keyword } => write!(f, "{keyword} has an invalid value"),
            Self::MalformedLine => f.write_str("could not be read (unbalanced quotes?)"),
            Self::InvalidUtf8 => f.write_str("is not valid UTF-8"),
            Self::IncludeCycle => f.write_str("Include refers back to itself"),
            Self::IncludeDepthExceeded => f.write_str("Include is nested too deeply"),
            Self::FileLimitExceeded => f.write_str("too many included files"),
            Self::FileTooLarge => f.write_str("file is too large"),
            Self::LineLimitExceeded => f.write_str("file has too many lines; the rest was skipped"),
            Self::IncludeReadFailed => f.write_str("included file could not be read"),
            Self::UnusableProxyJump { alias } => {
                write!(f, "{alias} was not imported: its ProxyJump can't be used")
            }
            Self::InvalidDomainHost { error } => write!(f, "host is not valid: {error}"),
        }
    }
}

impl std::fmt::Display for Warning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            write!(f, "{}: {}", self.file.display(), self.kind)
        } else {
            write!(f, "{}:{}: {}", self.file.display(), self.line, self.kind)
        }
    }
}

/// Parsed OpenSSH config AST ready for host resolution via [`ParsedConfig::resolve_all`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedConfig {
    pub(crate) sections: Vec<parser::HostSection>,
    pub(crate) warnings: Vec<Warning>,
    pub(crate) opts: ParseOptions,
}

/// Resolved output of [`ParsedConfig::resolve_all`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportResult {
    /// Concrete imported hosts in order of first declaration.
    pub hosts: Vec<ImportedHost>,
    /// All warnings collected while parsing and resolving.
    pub warnings: Vec<Warning>,
}

/// A single resolved host entry from an OpenSSH config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedHost {
    /// Concrete `Host` alias from the config file.
    pub alias: String,
    /// Effective target hostname (after `HostName` and `%h` expansion, or `alias`).
    pub hostname: String,
    /// Effective remote login user, if specified.
    pub user: Option<String>,
    /// Effective TCP port (defaults to `22`).
    pub port: u16,
    /// Accumulated `IdentityFile` paths (with `~` and token expansion applied).
    pub identity_files: Vec<PathBuf>,
    /// Effective `ProxyJump` hop list (`ProxyJump none` yields an empty vec).
    pub proxy_jump: Vec<JumpSpec>,
    /// File path and 1-based line number where this alias was first declared.
    pub source: (PathBuf, usize),
}

/// A single hop in an OpenSSH `ProxyJump` chain (`[user@]host[:port]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpSpec {
    /// Optional login user for this jump hop.
    pub user: Option<String>,
    /// Hostname, IP literal, or SSH config alias for this jump hop.
    pub host: String,
    /// Optional TCP port for this jump hop.
    pub port: Option<u16>,
}

/// Return the default OpenSSH user config path (`<home>/.ssh/config`).
#[must_use]
pub fn default_config_path(home: &Path) -> PathBuf {
    home.join(".ssh").join("config")
}

/// Parse an OpenSSH config from a UTF-8 string without filesystem access.
///
/// Never panics. Any `Include` directives emit [`WarningKind::IncludeReadFailed`];
/// use [`load`] to resolve `Include` directives against a [`ConfigFs`].
#[must_use]
pub fn parse_str(text: &str, opts: &ParseOptions) -> ParsedConfig {
    parse_bytes(text.as_bytes(), opts)
}

/// Parse an OpenSSH config from arbitrary bytes without filesystem access.
///
/// Non-UTF-8 lines emit [`WarningKind::InvalidUtf8`] and are skipped. Never panics.
#[must_use]
pub fn parse_bytes(bytes: &[u8], opts: &ParseOptions) -> ParsedConfig {
    parser::parse_bytes_internal(bytes, PathBuf::from("<memory>"), opts)
}

/// Load and parse an OpenSSH config file from `path` via `fs`, resolving `Include`
/// directives with globbing, cycle detection, and resource limits.
///
/// # Errors
/// Returns [`ImportError::Io`] if the root file at `path` cannot be opened or read.
/// Non-fatal issues (oversized files, invalid UTF-8, include cycles, unsupported
/// directives) are recorded as [`Warning`]s rather than failing the import.
pub fn load(
    path: &Path,
    fs: &dyn ConfigFs,
    opts: &ParseOptions,
) -> Result<ParsedConfig, ImportError> {
    parser::load_internal(path, fs, opts)
}
