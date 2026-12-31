//! Effective host configuration resolution (OpenSSH first-wins semantics).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::fs::expand_tilde;
use crate::parser::{Directive, HostSection};
use crate::{
    ImportResult, ImportedHost, JumpSpec, ParseOptions, ParsedConfig, Warning, WarningKind,
};

impl ParsedConfig {
    /// Evaluate all parsed `Host` sections in file order for every concrete
    /// (non-wildcard, non-negated) `Host` alias, using OpenSSH first-obtained-wins
    /// semantics.
    #[must_use]
    pub fn resolve_all(&self) -> ImportResult {
        let mut warnings = self.warnings.clone();

        // Collect unique concrete aliases in order of first appearance.
        let mut seen = HashSet::new();
        let mut aliases: Vec<(String, (PathBuf, usize))> = Vec::new();

        for section in &self.sections {
            if let Some(own) = &section.own_patterns {
                for alias in own.concrete_aliases() {
                    // Only emit aliases that can actually match this section's
                    // enclosing conditions (e.g. conditional Include).
                    if section.matches(alias) && seen.insert(alias.to_owned()) {
                        aliases.push((alias.to_owned(), section.source.clone()));
                    }
                }
            }
        }

        let mut hosts = Vec::with_capacity(aliases.len());
        for (alias, source) in aliases {
            hosts.push(resolve_alias(
                &alias,
                source,
                &self.sections,
                &self.opts,
                &mut warnings,
            ));
        }

        ImportResult { hosts, warnings }
    }
}

fn resolve_alias(
    alias: &str,
    source: (PathBuf, usize),
    sections: &[HostSection],
    opts: &ParseOptions,
    warnings: &mut Vec<Warning>,
) -> ImportedHost {
    let mut hostname: Option<String> = None;
    let mut user: Option<String> = None;
    let mut port: Option<u16> = None;
    let mut raw_identity_files: Vec<String> = Vec::new();
    let mut proxy_jump: Option<Vec<JumpSpec>> = None;

    for section in sections {
        if !section.matches(alias) {
            continue;
        }
        for (line_no, directive) in &section.directives {
            match directive {
                Directive::HostName(raw) => {
                    if hostname.is_none() {
                        hostname = Some(expand_hostname_tokens(raw, alias));
                    }
                }
                Directive::User(u) => {
                    if user.is_none() {
                        user = Some(u.clone());
                    }
                }
                Directive::Port(p) => {
                    if port.is_none() {
                        port = Some(*p);
                    }
                }
                Directive::IdentityFile(raw_path) => {
                    raw_identity_files.push(raw_path.clone());
                }
                Directive::ProxyJump(raw_jump) => {
                    if proxy_jump.is_none() {
                        match parse_proxy_jump(raw_jump) {
                            Some(specs) => proxy_jump = Some(specs),
                            None => warnings.push(Warning {
                                file: section.source.0.clone(),
                                line: *line_no,
                                kind: WarningKind::InvalidValue {
                                    keyword: "ProxyJump".to_owned(),
                                },
                            }),
                        }
                    }
                }
            }
        }
    }

    let effective_hostname = hostname.unwrap_or_else(|| alias.to_owned());
    let effective_port = port.unwrap_or(22);

    let mut identity_files = Vec::new();
    let mut seen_paths = HashSet::new();
    for raw in &raw_identity_files {
        let expanded = expand_identity_path(
            raw,
            opts.home_dir.as_deref(),
            opts.local_user.as_deref(),
            user.as_deref(),
            &effective_hostname,
            alias,
            effective_port,
        );
        if seen_paths.insert(expanded.clone()) {
            identity_files.push(expanded);
        }
    }

    ImportedHost {
        alias: alias.to_owned(),
        hostname: effective_hostname,
        user,
        port: effective_port,
        identity_files,
        proxy_jump: proxy_jump.unwrap_or_default(),
        source,
    }
}

/// Expand `ssh_config(5)` `HostName` tokens (`%%` and `%h`).
fn expand_hostname_tokens(raw: &str, alias: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('%') => out.push('%'),
                Some('h') => out.push_str(alias),
                Some(other) => {
                    out.push('%');
                    out.push(other);
                }
                None => out.push('%'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Best-effort expansion of `~` and `%d`/`%u`/`%r`/`%h`/`%n`/`%p`/`%%` in `IdentityFile`.
fn expand_identity_path(
    raw: &str,
    home_dir: Option<&Path>,
    local_user: Option<&str>,
    remote_user: Option<&str>,
    hostname: &str,
    alias: &str,
    port: u16,
) -> PathBuf {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.next() {
                Some('%') => out.push('%'),
                Some('d') => {
                    if let Some(h) = home_dir.and_then(|p| p.to_str()) {
                        out.push_str(h);
                    } else {
                        out.push_str("%d");
                    }
                }
                Some('u') => {
                    if let Some(u) = local_user {
                        out.push_str(u);
                    } else {
                        out.push_str("%u");
                    }
                }
                Some('r') => {
                    if let Some(u) = remote_user.or(local_user) {
                        out.push_str(u);
                    } else {
                        out.push_str("%r");
                    }
                }
                Some('h') => out.push_str(hostname),
                Some('n') => out.push_str(alias),
                Some('p') => out.push_str(&port.to_string()),
                Some(other) => {
                    out.push('%');
                    out.push(other);
                }
                None => out.push('%'),
            }
        } else {
            out.push(c);
        }
    }

    expand_tilde(&out, home_dir)
}

/// Parse an OpenSSH `ProxyJump` value: `none` or a comma-separated list of `[user@]host[:port]`.
pub(crate) fn parse_proxy_jump(raw: &str) -> Option<Vec<JumpSpec>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("none") {
        return Some(Vec::new());
    }

    let mut specs = Vec::new();
    for part in trimmed.split(',') {
        specs.push(parse_jump_spec(part)?);
    }
    Some(specs)
}

fn parse_jump_spec(raw: &str) -> Option<JumpSpec> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }

    let s = if s.len() >= 6 && s[..6].eq_ignore_ascii_case("ssh://") {
        &s[6..]
    } else {
        s
    };

    let (user, rest) = match s.rfind('@') {
        Some(idx) => {
            let u = &s[..idx];
            if u.is_empty() {
                return None;
            }
            (Some(u.to_owned()), &s[idx + 1..])
        }
        None => (None, s),
    };

    let (host, port) = if let Some(after) = rest.strip_prefix('[') {
        let close = after.find(']')?;
        let h = &after[..close];
        if h.is_empty() {
            return None;
        }
        let tail = &after[close + 1..];
        let p = if let Some(port_str) = tail.strip_prefix(':') {
            let p = port_str.parse::<u16>().ok()?;
            if p == 0 {
                return None;
            }
            Some(p)
        } else if tail.is_empty() {
            None
        } else {
            return None;
        };
        (h.to_owned(), p)
    } else if rest.matches(':').count() == 1 {
        let (h, port_str) = rest.split_once(':')?;
        if h.is_empty() {
            return None;
        }
        let p = port_str.parse::<u16>().ok()?;
        if p == 0 {
            return None;
        }
        (h.to_owned(), Some(p))
    } else {
        if rest.is_empty() {
            return None;
        }
        (rest.to_owned(), None)
    };

    Some(JumpSpec { user, host, port })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_jump_parsing_cases() {
        assert_eq!(parse_proxy_jump("none"), Some(vec![]));
        assert_eq!(parse_proxy_jump("NONE"), Some(vec![]));
        assert_eq!(
            parse_proxy_jump("bastion"),
            Some(vec![JumpSpec {
                user: None,
                host: "bastion".into(),
                port: None,
            }])
        );
        assert_eq!(
            parse_proxy_jump("ssh://alice@bastion:2222,bob@[::1]:2200"),
            Some(vec![
                JumpSpec {
                    user: Some("alice".into()),
                    host: "bastion".into(),
                    port: Some(2222),
                },
                JumpSpec {
                    user: Some("bob".into()),
                    host: "::1".into(),
                    port: Some(2200),
                },
            ])
        );
        assert_eq!(parse_proxy_jump(""), None);
        assert_eq!(parse_proxy_jump("host:0"), None);
        assert_eq!(parse_proxy_jump("host:abc"), None);
        assert_eq!(parse_proxy_jump("@host"), None);
        assert_eq!(parse_proxy_jump("[::1"), None);
        assert_eq!(parse_proxy_jump("a,,b"), None);
    }

    #[test]
    fn hostname_token_expansion() {
        assert_eq!(
            expand_hostname_tokens("%h.internal.example", "web1"),
            "web1.internal.example"
        );
        assert_eq!(expand_hostname_tokens("%%h-%h", "db"), "%h-db");
    }
}
