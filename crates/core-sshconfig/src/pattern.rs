//! OpenSSH wildcard and `Host` pattern-list matching.

/// Match `text` against an OpenSSH wildcard pattern supporting `*` and `?`.
///
/// Iterative O(n * m) worst-case algorithm with no recursion.
#[must_use]
pub(crate) fn wildcard_match(pattern: &str, text: &str) -> bool {
    // Nearly every pattern is a plain name, and each is compared with every other one.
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
            star_ti = ti;
            pi += 1;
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

/// A single `Host` directive's pattern list (e.g. `*.prod !db.prod`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HostPatterns {
    patterns: Vec<String>,
}

impl HostPatterns {
    pub(crate) fn new(patterns: Vec<String>) -> Self {
        Self { patterns }
    }

    pub(crate) fn match_all() -> Self {
        Self {
            patterns: vec!["*".to_owned()],
        }
    }

    /// Evaluate OpenSSH `Host` pattern-list semantics against `alias`:
    /// - If any negated pattern (`!pat`) matches, returns `false`.
    /// - Otherwise, returns `true` iff at least one positive pattern matches.
    #[must_use]
    pub(crate) fn matches(&self, alias: &str) -> bool {
        let mut positive_matched = false;
        for raw in &self.patterns {
            if let Some(neg) = raw.strip_prefix('!') {
                if !neg.is_empty() && wildcard_match(neg, alias) {
                    return false;
                }
            } else if !raw.is_empty() && wildcard_match(raw, alias) {
                positive_matched = true;
            }
        }
        positive_matched
    }

    /// Yield concrete (non-wildcard, non-negated, non-empty) aliases in order.
    pub(crate) fn concrete_aliases(&self) -> impl Iterator<Item = &str> {
        self.patterns
            .iter()
            .map(String::as_str)
            .filter(|p| is_concrete_alias(p))
    }
}

/// Returns `true` if `pattern` is a concrete host alias (not empty, not negated,
/// and contains no `*` or `?` wildcards).
#[must_use]
pub(crate) fn is_concrete_alias(pattern: &str) -> bool {
    !pattern.is_empty() && !pattern.starts_with('!') && !pattern.contains(['*', '?'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_matching_basics() {
        assert!(wildcard_match("*", "anything"));
        assert!(wildcard_match("*", ""));
        assert!(wildcard_match("*.prod", "web.prod"));
        assert!(!wildcard_match("*.prod", "web.staging"));
        assert!(wildcard_match("web-?", "web-1"));
        assert!(!wildcard_match("web-?", "web-10"));
        assert!(wildcard_match("a*b*c", "axxxbyyyc"));
        assert!(!wildcard_match("a*b*c", "axxxbyyy"));
        assert!(wildcard_match("exact", "exact"));
        assert!(!wildcard_match("exact", "exact2"));
    }

    #[test]
    fn host_patterns_negation_wins() {
        let hp = HostPatterns::new(vec!["*.prod".into(), "!db.prod".into()]);
        assert!(hp.matches("web.prod"));
        assert!(!hp.matches("db.prod"));
        assert!(!hp.matches("web.dev"));

        // Negation before positive also wins
        let hp2 = HostPatterns::new(vec!["!db.prod".into(), "*.prod".into()]);
        assert!(!hp2.matches("db.prod"));
        assert!(hp2.matches("api.prod"));
    }

    #[test]
    fn concrete_aliases_filter() {
        let hp = HostPatterns::new(vec![
            "web-1".into(),
            "*.prod".into(),
            "!db.prod".into(),
            "app-?".into(),
            "bastion".into(),
        ]);
        let concrete: Vec<&str> = hp.concrete_aliases().collect();
        assert_eq!(concrete, vec!["web-1", "bastion"]);
    }
}
