//! Line-oriented `ssh_config(5)` parser with bounded `Include` resolution.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::fs::{ConfigFs, expand_include_pattern};
use crate::pattern::HostPatterns;
use crate::{ImportError, ParseOptions, ParsedConfig, Warning, WarningKind};

/// A single directive parsed from a config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Directive {
    HostName(String),
    User(String),
    Port(u16),
    IdentityFile(String),
    ProxyJump(String),
}

/// A `Host` section (or implicit top-level section) together with its enclosing
/// `Host` conditions (when reached via a conditional `Include`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HostSection {
    /// Every pattern list in this stack must match an alias for the section to apply.
    pub(crate) conditions: Vec<HostPatterns>,
    /// Own `Host` patterns (for discovering concrete aliases). `None` for the implicit
    /// top-level section before any `Host` directive.
    pub(crate) own_patterns: Option<HostPatterns>,
    /// File and 1-based line where this `Host` section started.
    pub(crate) source: (PathBuf, usize),
    /// Supported directives in file order.
    pub(crate) directives: Vec<(usize, Directive)>,
}

impl HostSection {
    pub(crate) fn matches(&self, alias: &str) -> bool {
        self.conditions.iter().all(|c| c.matches(alias))
    }
}

struct ParseState<'a> {
    opts: &'a ParseOptions,
    ssh_dir: PathBuf,
    sections: Vec<HostSection>,
    warnings: Vec<Warning>,
    active_stack: BTreeSet<PathBuf>,
    files_read: usize,
}

pub(crate) fn parse_bytes_internal(
    bytes: &[u8],
    source_path: PathBuf,
    opts: &ParseOptions,
) -> ParsedConfig {
    let ssh_dir = effective_ssh_dir(opts, &source_path);
    let mut state = ParseState {
        opts,
        ssh_dir,
        sections: Vec::new(),
        warnings: Vec::new(),
        active_stack: BTreeSet::new(),
        files_read: 1,
    };

    parse_buffer(bytes, &source_path, None, &[], 0, &mut state);

    ParsedConfig {
        sections: state.sections,
        warnings: state.warnings,
        opts: opts.clone(),
    }
}

pub(crate) fn load_internal(
    root_path: &Path,
    fs: &dyn ConfigFs,
    opts: &ParseOptions,
) -> Result<ParsedConfig, ImportError> {
    let bytes = fs
        .read(root_path, opts.max_file_bytes)
        .map_err(|source| ImportError::Io {
            path: root_path.to_path_buf(),
            source,
        })?;

    let ssh_dir = effective_ssh_dir(opts, root_path);
    let mut state = ParseState {
        opts,
        ssh_dir,
        sections: Vec::new(),
        warnings: Vec::new(),
        active_stack: BTreeSet::new(),
        files_read: 1,
    };

    let canon = fs.canonicalize(root_path);
    state.active_stack.insert(canon.clone());
    parse_buffer(&bytes, root_path, Some(fs), &[], 0, &mut state);
    state.active_stack.remove(&canon);

    Ok(ParsedConfig {
        sections: state.sections,
        warnings: state.warnings,
        opts: opts.clone(),
    })
}

fn effective_ssh_dir(opts: &ParseOptions, root_path: &Path) -> PathBuf {
    if let Some(dir) = &opts.ssh_dir {
        return dir.clone();
    }
    if let Some(home) = &opts.home_dir {
        return home.join(".ssh");
    }
    root_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn parse_buffer(
    bytes: &[u8],
    file_path: &Path,
    fs: Option<&dyn ConfigFs>,
    enclosing_conditions: &[HostPatterns],
    depth: usize,
    state: &mut ParseState<'_>,
) {
    if bytes.len() > state.opts.max_file_bytes {
        state.warnings.push(Warning {
            file: file_path.to_path_buf(),
            line: 0,
            kind: WarningKind::FileTooLarge,
        });
        return;
    }

    // Start with an implicit top-level section inheriting `enclosing_conditions`.
    let mut current_conditions: Vec<HostPatterns> = if enclosing_conditions.is_empty() {
        vec![HostPatterns::match_all()]
    } else {
        enclosing_conditions.to_vec()
    };
    let mut current_section = HostSection {
        conditions: current_conditions.clone(),
        own_patterns: None,
        source: (file_path.to_path_buf(), 1),
        directives: Vec::new(),
    };
    let mut in_match_block = false;
    let mut seen_host_in_file = false;

    for (idx, raw_line) in bytes.split(|&b| b == b'\n').enumerate() {
        let line_no = idx + 1;
        if line_no > state.opts.max_lines {
            state.warnings.push(Warning {
                file: file_path.to_path_buf(),
                line: line_no,
                kind: WarningKind::LineLimitExceeded,
            });
            break;
        }

        let raw_line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let Ok(mut line) = std::str::from_utf8(raw_line) else {
            state.warnings.push(Warning {
                file: file_path.to_path_buf(),
                line: line_no,
                kind: WarningKind::InvalidUtf8,
            });
            continue;
        };

        if line_no == 1
            && let Some(stripped) = line.strip_prefix('\u{feff}')
        {
            line = stripped;
        }

        let parsed = match parse_line(line) {
            LineParse::Empty => continue,
            LineParse::Malformed => {
                if !in_match_block {
                    state.warnings.push(Warning {
                        file: file_path.to_path_buf(),
                        line: line_no,
                        kind: WarningKind::MalformedLine,
                    });
                }
                continue;
            }
            LineParse::Directive { keyword, args } => (keyword, args),
        };

        let (keyword, args) = parsed;

        if keyword.eq_ignore_ascii_case("match") {
            flush_section(&mut current_section, &mut state.sections);
            in_match_block = true;
            state.warnings.push(Warning {
                file: file_path.to_path_buf(),
                line: line_no,
                kind: WarningKind::UnsupportedMatchBlock,
            });
            continue;
        }

        if keyword.eq_ignore_ascii_case("host") {
            flush_section(&mut current_section, &mut state.sections);
            in_match_block = false;
            seen_host_in_file = true;

            if args.is_empty() {
                state.warnings.push(Warning {
                    file: file_path.to_path_buf(),
                    line: line_no,
                    kind: WarningKind::InvalidValue {
                        keyword: "Host".to_owned(),
                    },
                });
                // Enter a section that matches nothing so directives below don't bleed.
                current_conditions = vec![HostPatterns::new(Vec::new())];
                current_section = HostSection {
                    conditions: current_conditions.clone(),
                    own_patterns: None,
                    source: (file_path.to_path_buf(), line_no),
                    directives: Vec::new(),
                };
                continue;
            }

            let own = HostPatterns::new(args);
            let mut conds = enclosing_conditions.to_vec();
            conds.push(own.clone());
            current_conditions = conds;
            current_section = HostSection {
                conditions: current_conditions.clone(),
                own_patterns: Some(own),
                source: (file_path.to_path_buf(), line_no),
                directives: Vec::new(),
            };
            continue;
        }

        if in_match_block {
            continue;
        }

        if keyword.eq_ignore_ascii_case("include") {
            if args.is_empty() {
                state.warnings.push(Warning {
                    file: file_path.to_path_buf(),
                    line: line_no,
                    kind: WarningKind::InvalidValue {
                        keyword: "Include".to_owned(),
                    },
                });
                continue;
            }

            let Some(fs_impl) = fs else {
                // `parse_str` / `parse_bytes` has no filesystem: ignore Include with a warning.
                state.warnings.push(Warning {
                    file: file_path.to_path_buf(),
                    line: line_no,
                    kind: WarningKind::IncludeReadFailed,
                });
                continue;
            };

            // Flush directives accumulated before this Include so file order is preserved.
            flush_section(&mut current_section, &mut state.sections);

            // Determine enclosing conditions for the included file:
            // If we haven't seen a `Host` directive in this file yet, pass through
            // `enclosing_conditions` unchanged (unconditional at top level).
            // Otherwise, the Include is conditional on `current_conditions`.
            let include_conds: Vec<HostPatterns> = if seen_host_in_file {
                current_conditions.clone()
            } else {
                enclosing_conditions.to_vec()
            };

            for pattern in args {
                handle_include(
                    &pattern,
                    file_path,
                    line_no,
                    fs_impl,
                    &include_conds,
                    depth,
                    state,
                );
            }

            // Resume accumulating directives in the current section after the Include.
            current_section = HostSection {
                conditions: current_conditions.clone(),
                own_patterns: None,
                source: (file_path.to_path_buf(), line_no),
                directives: Vec::new(),
            };
            continue;
        }

        if keyword.eq_ignore_ascii_case("hostname") {
            match args.first() {
                Some(v) if !v.is_empty() => {
                    current_section
                        .directives
                        .push((line_no, Directive::HostName(v.clone())));
                }
                _ => warn_invalid(state, file_path, line_no, "HostName"),
            }
        } else if keyword.eq_ignore_ascii_case("user") {
            match args.first() {
                Some(v) if !v.is_empty() => {
                    current_section
                        .directives
                        .push((line_no, Directive::User(v.clone())));
                }
                _ => warn_invalid(state, file_path, line_no, "User"),
            }
        } else if keyword.eq_ignore_ascii_case("port") {
            match args.first().and_then(|s| s.parse::<u16>().ok()) {
                Some(p) if p > 0 => {
                    current_section
                        .directives
                        .push((line_no, Directive::Port(p)));
                }
                _ => warn_invalid(state, file_path, line_no, "Port"),
            }
        } else if keyword.eq_ignore_ascii_case("identityfile") {
            match args.first() {
                Some(v) if !v.is_empty() => {
                    current_section
                        .directives
                        .push((line_no, Directive::IdentityFile(v.clone())));
                }
                _ => warn_invalid(state, file_path, line_no, "IdentityFile"),
            }
        } else if keyword.eq_ignore_ascii_case("proxyjump") {
            match args.first() {
                Some(v) if !v.is_empty() => {
                    current_section
                        .directives
                        .push((line_no, Directive::ProxyJump(v.clone())));
                }
                _ => warn_invalid(state, file_path, line_no, "ProxyJump"),
            }
        } else {
            state.warnings.push(Warning {
                file: file_path.to_path_buf(),
                line: line_no,
                kind: WarningKind::UnsupportedDirective { keyword },
            });
        }
    }

    flush_section(&mut current_section, &mut state.sections);
}

fn handle_include(
    pattern: &str,
    from_file: &Path,
    line_no: usize,
    fs: &dyn ConfigFs,
    enclosing_conditions: &[HostPatterns],
    depth: usize,
    state: &mut ParseState<'_>,
) {
    if depth >= state.opts.max_include_depth {
        state.warnings.push(Warning {
            file: from_file.to_path_buf(),
            line: line_no,
            kind: WarningKind::IncludeDepthExceeded,
        });
        return;
    }

    let max_candidates = state.opts.max_files.saturating_mul(4);
    let paths = expand_include_pattern(
        pattern,
        &state.ssh_dir,
        state.opts.home_dir.as_deref(),
        fs,
        max_candidates,
    );

    for inc_path in paths {
        let canon = fs.canonicalize(&inc_path);
        if state.active_stack.contains(&canon) {
            state.warnings.push(Warning {
                file: from_file.to_path_buf(),
                line: line_no,
                kind: WarningKind::IncludeCycle,
            });
            continue;
        }

        if state.files_read >= state.opts.max_files {
            state.warnings.push(Warning {
                file: from_file.to_path_buf(),
                line: line_no,
                kind: WarningKind::FileLimitExceeded,
            });
            return;
        }

        let bytes = match fs.read(&inc_path, state.opts.max_file_bytes) {
            Ok(b) => b,
            Err(_) => {
                state.warnings.push(Warning {
                    file: inc_path,
                    line: 0,
                    kind: WarningKind::IncludeReadFailed,
                });
                continue;
            }
        };

        state.files_read += 1;
        state.active_stack.insert(canon.clone());
        parse_buffer(
            &bytes,
            &inc_path,
            Some(fs),
            enclosing_conditions,
            depth + 1,
            state,
        );
        state.active_stack.remove(&canon);
    }
}

fn flush_section(section: &mut HostSection, out: &mut Vec<HostSection>) {
    if section.own_patterns.is_some() || !section.directives.is_empty() {
        let replacement = HostSection {
            conditions: Vec::new(),
            own_patterns: None,
            source: (PathBuf::new(), 0),
            directives: Vec::new(),
        };
        out.push(std::mem::replace(section, replacement));
    }
}

fn warn_invalid(state: &mut ParseState<'_>, file: &Path, line: usize, keyword: &str) {
    state.warnings.push(Warning {
        file: file.to_path_buf(),
        line,
        kind: WarningKind::InvalidValue {
            keyword: keyword.to_owned(),
        },
    });
}

enum LineParse {
    Empty,
    Malformed,
    Directive { keyword: String, args: Vec<String> },
}

fn parse_line(line: &str) -> LineParse {
    let trimmed = line.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return LineParse::Empty;
    }

    // Read keyword until whitespace or '='.
    let kw_end = trimmed.find([' ', '\t', '=']).unwrap_or(trimmed.len());
    let keyword = &trimmed[..kw_end];
    if keyword.is_empty() {
        return LineParse::Malformed;
    }

    let mut rest = trimmed[kw_end..].trim_start_matches([' ', '\t']);
    if let Some(after_eq) = rest.strip_prefix('=') {
        rest = after_eq.trim_start_matches([' ', '\t']);
    }

    let Some(args) = tokenize_args(rest) else {
        return LineParse::Malformed;
    };

    LineParse::Directive {
        keyword: keyword.to_owned(),
        args,
    }
}

/// Tokenize whitespace-separated arguments supporting `"..."` quoted spans.
/// Returns `None` on an unclosed double quote.
fn tokenize_args(input: &str) -> Option<Vec<String>> {
    let mut args = Vec::new();
    let mut chars = input.chars().peekable();

    loop {
        while matches!(chars.peek(), Some(' ' | '\t')) {
            chars.next();
        }
        let Some(&ch) = chars.peek() else {
            break;
        };

        let mut token = String::new();
        if ch == '"' {
            chars.next(); // consume opening quote
            let mut closed = false;
            for c in chars.by_ref() {
                if c == '"' {
                    closed = true;
                    break;
                }
                token.push(c);
            }
            if !closed {
                return None;
            }
        } else {
            while let Some(&c) = chars.peek() {
                if matches!(c, ' ' | '\t') {
                    break;
                }
                chars.next();
                if c == '"' {
                    let mut closed = false;
                    for qc in chars.by_ref() {
                        if qc == '"' {
                            closed = true;
                            break;
                        }
                        token.push(qc);
                    }
                    if !closed {
                        return None;
                    }
                } else {
                    token.push(c);
                }
            }
        }
        args.push(token);
    }

    Some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_handles_quotes_tabs_and_equals() {
        match parse_line("  IdentityFile = \"~/my keys/id_ed25519\"  ") {
            LineParse::Directive { keyword, args } => {
                assert_eq!(keyword, "IdentityFile");
                assert_eq!(args, vec!["~/my keys/id_ed25519"]);
            }
            _ => panic!("expected directive"),
        }

        match parse_line("Host\tweb-1 \"web 2\" *.prod") {
            LineParse::Directive { keyword, args } => {
                assert_eq!(keyword, "Host");
                assert_eq!(args, vec!["web-1", "web 2", "*.prod"]);
            }
            _ => panic!("expected directive"),
        }

        assert!(matches!(
            parse_line("HostName \"unclosed"),
            LineParse::Malformed
        ));
        assert!(matches!(parse_line("   # comment"), LineParse::Empty));
        assert!(matches!(parse_line("=bad"), LineParse::Malformed));
    }
}
