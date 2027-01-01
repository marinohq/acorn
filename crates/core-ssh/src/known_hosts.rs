//! OpenSSH `~/.ssh/known_hosts` parser, matcher, and SHA-256 fingerprint utilities.
//!
//! Supports:
//! - Plain host patterns: comma-separated lists, `*`/`?` wildcards, `!` negation, `[host]:port`
//! - Hashed entries: `|1|base64_salt|base64_hash` (HMAC-SHA1)
//! - Markers: `@cert-authority` and `@revoked`
//! - Comments (`#...`) and blank lines
//! - Bounded input sizes and non-panicking recovery on malformed lines (reported as warnings)

use base64::Engine as _;
#[cfg(test)]
use base64::engine::general_purpose::STANDARD;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use core_domain::{KnownHost, KnownHostMarker, Port, Timestamp};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256};

/// Maximum total input size accepted by [`KnownHostsFile::parse`] (8 MiB).
pub const MAX_KNOWN_HOSTS_BYTES: usize = 8 * 1024 * 1024;
/// Maximum number of lines processed by [`KnownHostsFile::parse`].
pub const MAX_KNOWN_HOSTS_LINES: usize = 100_000;
/// Maximum byte length of a single line (32 KiB).
pub const MAX_LINE_BYTES: usize = 32 * 1024;
/// Maximum number of comma-separated patterns on a single line.
pub const MAX_PATTERNS_PER_LINE: usize = 256;
/// Maximum base64 key blob length (matches `core_domain::KnownHost`).
pub const MAX_KEY_BLOB_B64_BYTES: usize = 16 * 1024;

const B64_INDIFFERENT: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// Compute an OpenSSH SHA-256 fingerprint (`SHA256:<base64-no-padding>`) from a raw
/// SSH wire-format public key blob.
#[must_use]
pub fn fingerprint_sha256(key_blob: &[u8]) -> String {
    let digest = Sha256::digest(key_blob);
    format!("SHA256:{}", STANDARD_NO_PAD.encode(digest))
}

/// Decode a base64-encoded OpenSSH public key blob and compute its `SHA256:...` fingerprint.
///
/// Returns `None` if `base64_blob` is empty, exceeds [`MAX_KEY_BLOB_B64_BYTES`], or is not
/// valid standard base64.
#[must_use]
pub fn fingerprint_sha256_base64(base64_blob: &str) -> Option<String> {
    if base64_blob.is_empty() || base64_blob.len() > MAX_KEY_BLOB_B64_BYTES {
        return None;
    }
    let decoded = B64_INDIFFERENT.decode(base64_blob).ok()?;
    if decoded.is_empty() {
        return None;
    }
    Some(fingerprint_sha256(&decoded))
}

/// A non-fatal warning recorded while parsing a `known_hosts` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseWarning {
    /// 1-based line number where the issue occurred (0 for file-level bounds).
    pub line: usize,
    /// Human-readable description of why the line was skipped.
    pub reason: String,
}

/// How an entry matches target `(host, port)` pairs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostMatcher {
    /// Comma-separated plain OpenSSH host patterns (with optional `!` negation and `*`/`?`).
    Patterns(Vec<HostPattern>),
    /// OpenSSH `|1|salt|hash` HMAC-SHA1 hashed host entry.
    Hashed {
        /// Decoded HMAC-SHA1 salt bytes.
        salt: Vec<u8>,
        /// Expected 20-byte HMAC-SHA1 digest.
        hash: [u8; 20],
    },
}

/// A single host pattern token from a `known_hosts` line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostPattern {
    /// Whether the pattern was prefixed with `!` (negation).
    pub negated: bool,
    /// Lowercased pattern text (e.g. `example.com`, `*.example.com`, `[host]:2222`).
    pub pattern: String,
}

/// One parsed entry from an OpenSSH `known_hosts` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownHostEntry {
    /// 1-based line number in the source file.
    pub line: usize,
    /// Marker (`Trusted`, `CertAuthority`, or `Revoked`).
    pub marker: KnownHostMarker,
    /// Host matching rule (plain pattern list or hashed).
    pub hosts: HostMatcher,
    /// OpenSSH key algorithm name (e.g. `ssh-ed25519`).
    pub algorithm: String,
    /// Base64-encoded public key blob as written in `known_hosts`.
    pub public_key: String,
    /// OpenSSH `SHA256:...` fingerprint of the decoded key blob.
    pub fingerprint: String,
    /// Optional trailing comment.
    pub comment: Option<String>,
}

impl KnownHostEntry {
    /// Returns `true` if this entry uses an OpenSSH `|1|...` hashed host field.
    #[must_use]
    pub fn is_hashed(&self) -> bool {
        matches!(self.hosts, HostMatcher::Hashed { .. })
    }

    /// Returns `true` if this entry matches `(host, port)` per OpenSSH semantics.
    #[must_use]
    pub fn matches(&self, host: &str, port: Port) -> bool {
        let host_norm = normalize_host(host);
        if host_norm.is_empty() {
            return false;
        }
        match &self.hosts {
            HostMatcher::Patterns(patterns) => match_pattern_list(patterns, &host_norm, port),
            HostMatcher::Hashed { salt, hash } => match_hashed(salt, hash, &host_norm, port),
        }
    }
}

/// Result of converting a [`KnownHostsFile`] into [`core_domain::KnownHost`] records for import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportReport {
    /// Validated domain [`KnownHost`] entries ready to store in a vault.
    pub imported: Vec<KnownHost>,
    /// Number of hashed (`|1|...`) entries that could not be converted to plaintext patterns.
    pub skipped_hashed: usize,
    /// Other entries skipped during conversion (e.g. negated patterns or invalid fields).
    pub skipped_other: Vec<ParseWarning>,
}

/// A parsed, read-only representation of an OpenSSH `known_hosts` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownHostsFile {
    entries: Vec<KnownHostEntry>,
    warnings: Vec<ParseWarning>,
}

impl KnownHostsFile {
    /// An empty `KnownHostsFile` with no entries and no warnings.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Read a `known_hosts` file. A missing one is empty.
    #[must_use]
    pub fn load(path: &std::path::Path) -> Self {
        Self::try_load(path).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not read a known_hosts file");
            Self::empty()
        })
    }

    /// Read a `known_hosts` file. A missing one is empty.
    ///
    /// # Errors
    /// If the file is there but can't be read. Its keys, revoked ones too, are then unknown.
    pub fn try_load(path: &std::path::Path) -> std::io::Result<Self> {
        match std::fs::read(path) {
            // Lossy: one odd byte, say in a comment, must not hide every other key.
            Ok(bytes) => Ok(Self::parse(&String::from_utf8_lossy(&bytes))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::empty()),
            Err(e) => Err(e),
        }
    }

    /// Parse OpenSSH `known_hosts` text.
    ///
    /// Never panics on arbitrary input. Malformed or oversized lines are skipped with
    /// line-numbered [`ParseWarning`] entries.
    #[must_use]
    pub fn parse(input: &str) -> Self {
        let mut entries = Vec::new();
        let mut warnings = Vec::new();

        let slice = if input.len() > MAX_KNOWN_HOSTS_BYTES {
            warnings.push(ParseWarning {
                line: 0,
                reason: format!("input exceeded {MAX_KNOWN_HOSTS_BYTES} byte limit; truncated"),
            });
            // Find a valid UTF-8 char boundary at or below MAX_KNOWN_HOSTS_BYTES.
            let mut end = MAX_KNOWN_HOSTS_BYTES;
            while end > 0 && !input.is_char_boundary(end) {
                end -= 1;
            }
            &input[..end]
        } else {
            input
        };

        for (idx, raw_line) in slice.lines().enumerate() {
            let line_no = idx + 1;
            if line_no > MAX_KNOWN_HOSTS_LINES {
                warnings.push(ParseWarning {
                    line: line_no,
                    reason: format!("exceeded {MAX_KNOWN_HOSTS_LINES} line limit; stopped"),
                });
                break;
            }
            if raw_line.len() > MAX_LINE_BYTES {
                warnings.push(ParseWarning {
                    line: line_no,
                    reason: format!("line exceeded {MAX_LINE_BYTES} byte limit"),
                });
                continue;
            }

            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }

            match parse_entry_line(line_no, trimmed) {
                Ok(entry) => entries.push(entry),
                Err(reason) => warnings.push(ParseWarning {
                    line: line_no,
                    reason,
                }),
            }
        }

        Self { entries, warnings }
    }

    /// All successfully parsed entries.
    #[must_use]
    pub fn entries(&self) -> &[KnownHostEntry] {
        &self.entries
    }

    /// Non-fatal parse warnings for skipped lines.
    #[must_use]
    pub fn warnings(&self) -> &[ParseWarning] {
        &self.warnings
    }

    /// Return all entries matching `(host, port)`.
    #[must_use]
    pub fn matching(&self, host: &str, port: Port) -> Vec<&KnownHostEntry> {
        self.entries
            .iter()
            .filter(|e| e.matches(host, port))
            .collect()
    }

    /// Convert plain entries into [`core_domain::KnownHost`] records for vault import.
    ///
    /// Hashed entries cannot be expanded back into hostnames; they remain matchable in
    /// `KnownHostsFile` and are counted in [`ImportReport::skipped_hashed`].
    #[must_use]
    pub fn to_domain_known_hosts(&self, added_at: Timestamp) -> ImportReport {
        let mut imported = Vec::new();
        let mut skipped_hashed = 0usize;
        let mut skipped_other = Vec::new();

        for entry in &self.entries {
            match &entry.hosts {
                HostMatcher::Hashed { .. } => {
                    skipped_hashed += 1;
                }
                HostMatcher::Patterns(patterns) => {
                    if patterns.iter().any(|p| p.negated) {
                        skipped_other.push(ParseWarning {
                            line: entry.line,
                            reason: "entry with negated host pattern cannot be imported as standalone KnownHost".into(),
                        });
                        continue;
                    }
                    for pat in patterns {
                        let (host_pat, port) = split_bracketed_host_port(&pat.pattern);
                        let kh = KnownHost {
                            pattern: host_pat.to_owned(),
                            port,
                            algorithm: entry.algorithm.clone(),
                            public_key: entry.public_key.clone(),
                            marker: entry.marker,
                            added_at,
                            comment: entry.comment.clone(),
                            server: None,
                            newer: core_domain::Newer::default(),
                        };
                        if let Err(err) = kh.validate() {
                            skipped_other.push(ParseWarning {
                                line: entry.line,
                                reason: format!("invalid KnownHost for pattern: {err}"),
                            });
                        } else {
                            imported.push(kh);
                        }
                    }
                }
            }
        }

        ImportReport {
            imported,
            skipped_hashed,
            skipped_other,
        }
    }
}

fn parse_entry_line(line: usize, trimmed: &str) -> Result<KnownHostEntry, String> {
    let (marker, rest) = if trimmed.starts_with('@') {
        let (tok, after) = split_first_ws(trimmed);
        let m = match tok {
            "@cert-authority" => KnownHostMarker::CertAuthority,
            "@revoked" => KnownHostMarker::Revoked,
            _ => return Err("unknown marker".into()),
        };
        (m, after)
    } else {
        (KnownHostMarker::Trusted, trimmed)
    };

    let (hosts_tok, rest) = split_first_ws(rest);
    if hosts_tok.is_empty() {
        return Err("missing host pattern".into());
    }

    let (alg_tok, rest) = split_first_ws(rest);
    if alg_tok.is_empty() {
        return Err("missing key algorithm".into());
    }
    if alg_tok.len() > 64 || !alg_tok.chars().all(|c| c.is_ascii_graphic()) {
        return Err("invalid key algorithm".into());
    }

    let (key_tok, comment_rest) = split_first_ws(rest);
    if key_tok.is_empty() {
        return Err("missing public key".into());
    }
    if key_tok.len() > MAX_KEY_BLOB_B64_BYTES {
        return Err("public key exceeds maximum length".into());
    }
    if !key_tok
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
    {
        return Err("invalid characters in public key base64".into());
    }
    let decoded = B64_INDIFFERENT
        .decode(key_tok)
        .map_err(|_| "invalid base64 in public key".to_owned())?;
    if decoded.is_empty() {
        return Err("empty decoded public key".into());
    }

    let hosts = parse_host_matcher(hosts_tok)?;
    let fingerprint = fingerprint_sha256(&decoded);
    let comment = {
        let c = comment_rest.trim();
        if c.is_empty() {
            None
        } else {
            Some(c.to_owned())
        }
    };

    Ok(KnownHostEntry {
        line,
        marker,
        hosts,
        algorithm: alg_tok.to_owned(),
        public_key: key_tok.to_owned(),
        fingerprint,
        comment,
    })
}

fn split_first_ws(s: &str) -> (&str, &str) {
    let s = s.trim_start_matches([' ', '\t']);
    match s.find([' ', '\t']) {
        Some(pos) => (&s[..pos], &s[pos..]),
        None => (s, ""),
    }
}

fn parse_host_matcher(token: &str) -> Result<HostMatcher, String> {
    if token.starts_with('|') {
        return parse_hashed_host(token);
    }

    let mut patterns = Vec::new();
    for raw in token.split(',') {
        if patterns.len() >= MAX_PATTERNS_PER_LINE {
            return Err(format!("exceeded {MAX_PATTERNS_PER_LINE} host patterns"));
        }
        if raw.is_empty() {
            return Err("empty host pattern in comma list".into());
        }
        let (negated, pat) = match raw.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, raw),
        };
        if pat.is_empty() {
            return Err("empty negated host pattern".into());
        }
        if pat.chars().any(char::is_control) {
            return Err("control character in host pattern".into());
        }
        // Validate bracketed [host]:port syntax if it begins with '['.
        if pat.starts_with('[') {
            validate_bracketed_pattern(pat)?;
        }
        patterns.push(HostPattern {
            negated,
            pattern: pat.to_ascii_lowercase(),
        });
    }

    if patterns.is_empty() {
        return Err("empty host pattern list".into());
    }
    Ok(HostMatcher::Patterns(patterns))
}

fn validate_bracketed_pattern(pat: &str) -> Result<(), String> {
    let Some(close) = pat.find("]:") else {
        return Err("malformed bracketed host:port pattern".into());
    };
    let host_part = &pat[1..close];
    let port_part = &pat[close + 2..];
    if host_part.is_empty() {
        return Err("empty host in bracketed pattern".into());
    }
    let port_num: u16 = port_part
        .parse()
        .map_err(|_| "invalid port in bracketed pattern".to_owned())?;
    if port_num == 0 {
        return Err("port 0 in bracketed pattern".into());
    }
    Ok(())
}

fn parse_hashed_host(token: &str) -> Result<HostMatcher, String> {
    let mut parts = token.split('|');
    let empty = parts.next();
    let version = parts.next();
    let salt_b64 = parts.next();
    let hash_b64 = parts.next();
    let extra = parts.next();

    if empty != Some("") || version != Some("1") || extra.is_some() {
        return Err("unsupported or malformed hashed host entry".into());
    }
    let (Some(salt_b64), Some(hash_b64)) = (salt_b64, hash_b64) else {
        return Err("incomplete hashed host entry".into());
    };
    if salt_b64.is_empty() || hash_b64.is_empty() {
        return Err("empty salt or hash in hashed host entry".into());
    }
    let salt = B64_INDIFFERENT
        .decode(salt_b64)
        .map_err(|_| "invalid base64 salt in hashed host entry".to_owned())?;
    let hash_vec = B64_INDIFFERENT
        .decode(hash_b64)
        .map_err(|_| "invalid base64 digest in hashed host entry".to_owned())?;
    if salt.is_empty() || salt.len() > 64 {
        return Err("invalid salt length in hashed host entry".into());
    }
    let hash: [u8; 20] = hash_vec
        .try_into()
        .map_err(|_| "hashed host digest must be 20 bytes (SHA-1)".to_owned())?;

    Ok(HostMatcher::Hashed { salt, hash })
}

/// Normalize a hostname for OpenSSH matching: trim, strip outer `[` `]`, ASCII lowercase.
pub(crate) fn normalize_host(host: &str) -> String {
    let trimmed = host.trim();
    let unwrapped = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);
    unwrapped.to_ascii_lowercase()
}

/// Split `[host]:port` into `(host, Port)` or return `(pattern, Port::SSH)`.
pub(crate) fn split_bracketed_host_port(pat: &str) -> (&str, Port) {
    if let Some(rest) = pat.strip_prefix('[')
        && let Some(close) = rest.find("]:")
    {
        let host_part = &rest[..close];
        let port_part = &rest[close + 2..];
        if let Ok(p) = port_part.parse::<u16>()
            && let Ok(port) = Port::new(p)
        {
            return (host_part, port);
        }
    }
    (pat, Port::SSH)
}

fn match_pattern_list(patterns: &[HostPattern], host_norm: &str, port: Port) -> bool {
    let mut matched_positive = false;
    for pat in patterns {
        if single_pattern_matches(&pat.pattern, host_norm, port) {
            if pat.negated {
                return false;
            }
            matched_positive = true;
        }
    }
    matched_positive
}

/// Match a single lowercased OpenSSH host pattern against `(host_norm, port)`.
pub(crate) fn single_pattern_matches(pattern_lower: &str, host_norm: &str, port: Port) -> bool {
    let bracketed = format!("[{host_norm}]:{}", port.get());
    if port == Port::SSH {
        wildcard_match(pattern_lower, host_norm) || wildcard_match(pattern_lower, &bracketed)
    } else {
        wildcard_match(pattern_lower, &bracketed)
    }
}

fn match_hashed(salt: &[u8], expected_hash: &[u8; 20], host_norm: &str, port: Port) -> bool {
    let bracketed = format!("[{host_norm}]:{}", port.get());
    if port == Port::SSH {
        verify_hmac_sha1(salt, host_norm.as_bytes(), expected_hash)
            || verify_hmac_sha1(salt, bracketed.as_bytes(), expected_hash)
    } else {
        verify_hmac_sha1(salt, bracketed.as_bytes(), expected_hash)
    }
}

fn verify_hmac_sha1(salt: &[u8], data: &[u8], expected: &[u8; 20]) -> bool {
    let Ok(mut mac) = Hmac::<Sha1>::new_from_slice(salt) else {
        return false;
    };
    mac.update(data);
    mac.verify_slice(expected).is_ok()
}

/// Format an OpenSSH `|1|salt|hash` token for testing or hashing utilities.
#[cfg(test)]
pub(crate) fn format_hashed_host_for_test(salt: &[u8], host_token: &str) -> String {
    #[allow(clippy::expect_used)]
    let mut mac = Hmac::<Sha1>::new_from_slice(salt).expect("HMAC accepts any key length");
    mac.update(host_token.as_bytes());
    let digest = mac.finalize().into_bytes();
    format!("|1|{}|{}", STANDARD.encode(salt), STANDARD.encode(digest))
}

/// Iterative, O(N*M) worst-case wildcard matcher for `*` (any sequence) and `?` (any char).
///
/// Operates on `char` slices so it never splits UTF-8 code points and never suffers from
/// exponential backtracking.
pub(crate) fn wildcard_match(pattern: &str, text: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return pattern == text;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti: usize = 0;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_ti = ti;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// One odd byte used to make the whole file count as empty, so a server with a changed key
    /// looked like a new one.
    #[test]
    fn a_byte_that_is_not_utf8_hides_only_its_own_line() {
        let path = std::env::temp_dir().join(format!("acorn-known-hosts-{}", std::process::id()));
        let mut text = b"# caf\xe9\n".to_vec();
        text.extend(format!("web.example ssh-ed25519 {ED25519_KEY} caf").bytes());
        text.extend(b"\xe9\n");
        std::fs::write(&path, text).unwrap();
        let file = KnownHostsFile::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(file.entries.len(), 1);
        assert!(
            KnownHostsFile::try_load(&path).unwrap().entries.is_empty(),
            "missing"
        );
        // A folder is there, but can't be read as a file. (Not the temporary folder itself: on Windows
        // its path ends in a backslash, and such a path counts as missing.)
        std::fs::create_dir(&path).unwrap();
        let folder = KnownHostsFile::try_load(&path);
        std::fs::remove_dir(&path).unwrap();
        assert!(folder.is_err());
    }

    const ED25519_KEY: &str =
        "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";

    #[test]
    fn parses_plain_patterns_wildcards_negation_and_ports() {
        let input = format!(
            "\
# comment line
   # indented comment

example.com,10.0.0.1 ssh-ed25519 {ED25519_KEY} prod web
*.corp.example,!bad.corp.example ssh-ed25519 {ED25519_KEY}
[alt.example]:2222 ssh-ed25519 {ED25519_KEY}
[::1]:2222 ssh-ed25519 {ED25519_KEY}
host-?.example ssh-ed25519 {ED25519_KEY}
"
        );
        let kh = KnownHostsFile::parse(&input);
        assert!(kh.warnings().is_empty(), "warnings: {:?}", kh.warnings());
        assert_eq!(kh.entries().len(), 5);

        assert_eq!(kh.matching("example.com", Port::SSH).len(), 1);
        assert_eq!(kh.matching("EXAMPLE.COM", Port::SSH).len(), 1);
        assert_eq!(kh.matching("10.0.0.1", Port::SSH).len(), 1);
        assert_eq!(
            kh.matching("example.com", Port::new(2222).unwrap()).len(),
            0
        );

        assert_eq!(kh.matching("good.corp.example", Port::SSH).len(), 1);
        assert_eq!(kh.matching("bad.corp.example", Port::SSH).len(), 0);

        assert_eq!(
            kh.matching("alt.example", Port::new(2222).unwrap()).len(),
            1
        );
        assert_eq!(kh.matching("alt.example", Port::SSH).len(), 0);

        assert_eq!(kh.matching("::1", Port::new(2222).unwrap()).len(), 1);
        assert_eq!(kh.matching("[::1]", Port::new(2222).unwrap()).len(), 1);

        assert_eq!(kh.matching("host-a.example", Port::SSH).len(), 1);
        assert_eq!(kh.matching("host-ab.example", Port::SSH).len(), 0);
    }

    #[test]
    fn parses_and_matches_hashed_entries_including_non_default_port() {
        let salt = b"01234567890123456789"; // 20 bytes
        let hashed_default = format_hashed_host_for_test(salt, "secret.internal");
        let hashed_port = format_hashed_host_for_test(salt, "[secret.internal]:2222");

        let input = format!(
            "{hashed_default} ssh-ed25519 {ED25519_KEY}\n{hashed_port} ssh-ed25519 {ED25519_KEY}\n"
        );
        let kh = KnownHostsFile::parse(&input);
        assert!(kh.warnings().is_empty(), "{:?}", kh.warnings());
        assert_eq!(kh.entries().len(), 2);
        assert!(kh.entries()[0].is_hashed());

        assert_eq!(kh.matching("secret.internal", Port::SSH).len(), 1);
        assert_eq!(kh.matching("SECRET.INTERNAL", Port::SSH).len(), 1);
        assert_eq!(kh.matching("other.internal", Port::SSH).len(), 0);
        assert_eq!(
            kh.matching("secret.internal", Port::new(2222).unwrap())
                .len(),
            1
        );
        assert_eq!(
            kh.matching("secret.internal", Port::new(2200).unwrap())
                .len(),
            0
        );
    }

    #[test]
    fn parses_markers_and_skips_garbage_with_line_numbers() {
        let input = format!(
            "\
@cert-authority *.example.com ssh-ed25519 {ED25519_KEY} ca
@revoked * ssh-ed25519 {ED25519_KEY} compromised
@unknown example.com ssh-ed25519 {ED25519_KEY}
garbage-line-only-one-token
example.com ssh-ed25519 !!!not-base64!!!
|2|abc|def ssh-ed25519 {ED25519_KEY}
[unclosed ssh-ed25519 {ED25519_KEY}
"
        );
        let kh = KnownHostsFile::parse(&input);
        assert_eq!(kh.entries().len(), 2);
        assert_eq!(kh.entries()[0].marker, KnownHostMarker::CertAuthority);
        assert_eq!(kh.entries()[1].marker, KnownHostMarker::Revoked);
        assert_eq!(kh.matching("any.host", Port::new(2222).unwrap()).len(), 1);

        let warn_lines: Vec<usize> = kh.warnings().iter().map(|w| w.line).collect();
        assert_eq!(warn_lines, vec![3, 4, 5, 6, 7]);
    }

    #[test]
    fn sha256_fingerprint_matches_openssh_format() {
        // Known GitHub ssh-ed25519 key -> SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU
        let fp = fingerprint_sha256_base64(ED25519_KEY).unwrap();
        assert_eq!(fp, "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU");
        assert!(!fp.ends_with('='));
    }

    /// Written by `ssh-keygen -H`, for `web.example` and `[db.example]:2222`.
    #[test]
    fn names_hashed_by_openssh_are_recognised() {
        let file = KnownHostsFile::parse(&format!(
            "\
|1|vkf5bG02BEyAnQws9gIYdBWsHeo=|SA2njSRQpeG/R2NLg3L+5NdSVkQ= ssh-ed25519 {ED25519_KEY}
|1|hcfT5UqFm6nUFTlvnngFcRDnjA4=|qnnJ+xK4J8J1ttvZ3tzaTLd1EVk= ssh-ed25519 {ED25519_KEY}
"
        ));
        let known = |host, port| file.matching(host, Port::new(port).unwrap()).len();
        assert_eq!(
            (known("web.example", 22), known("db.example", 2222)),
            (1, 1)
        );
        assert_eq!(
            (known("web.example", 2222), known("db.example", 22)),
            (0, 0)
        );
        assert_eq!(known("web.example.org", 22), 0);
    }

    #[test]
    fn import_converts_plain_and_reports_hashed_and_negated() {
        let salt = b"01234567890123456789";
        let hashed = format_hashed_host_for_test(salt, "hidden.example");
        let input = format!(
            "\
a.example,[b.example]:2222 ssh-ed25519 {ED25519_KEY} pair
{hashed} ssh-ed25519 {ED25519_KEY}
*.corp,!bad.corp ssh-ed25519 {ED25519_KEY}
"
        );
        let kh = KnownHostsFile::parse(&input);
        let report = kh.to_domain_known_hosts(Timestamp(1234));
        assert_eq!(report.imported.len(), 2);
        assert_eq!(report.imported[0].pattern, "a.example");
        assert_eq!(report.imported[0].port, Port::SSH);
        assert_eq!(report.imported[1].pattern, "b.example");
        assert_eq!(report.imported[1].port, Port::new(2222).unwrap());
        assert_eq!(report.skipped_hashed, 1);
        assert_eq!(report.skipped_other.len(), 1);
        assert_eq!(report.skipped_other[0].line, 3);
    }

    /// Found by mutation testing: nothing noticed when these checks were changed.
    #[test]
    fn a_file_over_the_limit_is_cut_at_a_whole_character() {
        let line = "# é\n";
        let fits = line.repeat(MAX_KNOWN_HOSTS_BYTES / line.len() + 1);
        for shift in 0..line.len() {
            let input = format!("{}{fits}", "x".repeat(shift));
            let file = KnownHostsFile::parse(&input);
            assert!(file.warnings[0].reason.contains("truncated"));
        }
        let exact = "#".repeat(MAX_LINE_BYTES);
        assert!(KnownHostsFile::parse(&exact).warnings.is_empty());
    }

    #[test]
    fn lines_beyond_the_limit_are_not_read() {
        let full = "#\n".repeat(MAX_KNOWN_HOSTS_LINES);
        assert!(KnownHostsFile::parse(&full).warnings.is_empty());
        let over = KnownHostsFile::parse(&format!("{full}#\n"));
        assert_eq!(over.warnings.len(), 1);
        assert_eq!(over.warnings[0].line, MAX_KNOWN_HOSTS_LINES + 1);
    }

    #[test]
    fn malformed_hashed_hosts_are_refused() {
        let good = format_hashed_host_for_test(&[7; 20], "host");
        assert!(parse_hashed_host(&good).is_ok());
        assert!(parse_hashed_host(&format_hashed_host_for_test(&[7; 64], "host")).is_ok());
        assert!(parse_hashed_host(&format_hashed_host_for_test(&[7; 65], "host")).is_err());
        for bad in [
            good.replacen("|1|", "|2|", 1),
            format!("x{good}"),
            format!("{good}|more"),
            "|1|c2FsdA==|".to_owned(),
            "|1||c2FsdA==".to_owned(),
            "|1|c2FsdA==".to_owned(),
        ] {
            assert!(parse_hashed_host(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_star_also_stands_for_nothing() {
        assert!(wildcard_match("web*", "web"));
        assert!(wildcard_match("*.lan", "a.b.lan"));
        assert!(!wildcard_match("web*x", "web"));
    }

    #[test]
    fn oversized_line_is_skipped_with_warning() {
        let huge = format!(
            "{} ssh-ed25519 {ED25519_KEY}",
            "a".repeat(MAX_LINE_BYTES + 10)
        );
        let kh = KnownHostsFile::parse(&huge);
        assert!(kh.entries().is_empty());
        assert_eq!(kh.warnings().len(), 1);
        assert_eq!(kh.warnings()[0].line, 1);
    }

    proptest! {
        #[test]
        fn parser_never_panics_on_arbitrary_input(s in ".*") {
            let kh = KnownHostsFile::parse(&s);
            let _ = kh.matching("example.com", Port::SSH);
            let _ = kh.matching("example.com", Port::new(2222).unwrap());
            let _ = kh.to_domain_known_hosts(Timestamp(1));
        }

        #[test]
        fn wildcard_never_panics(pat in "[a-z*?\\[\\]:.!]{0,64}", text in "[a-z0-9.:\\[\\]]{0,64}") {
            let _ = wildcard_match(&pat, &text);
        }
    }
}
