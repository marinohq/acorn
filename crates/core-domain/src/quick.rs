use crate::{Hostname, Port, Username, ValidationError};

/// A parsed quick-connect string: `[user@]host[:port]`, with `[v6]:port` for IPv6.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickConnect {
    pub username: Option<Username>,
    pub hostname: Hostname,
    pub port: Port,
}

impl QuickConnect {
    /// Parse a quick-connect string. The username is split at the *last* `@`.
    ///
    /// # Errors
    /// Invalid hostname, username, or port.
    pub fn parse(input: &str) -> Result<Self, ValidationError> {
        let s = input.trim();
        let s = s.strip_prefix("ssh://").unwrap_or(s);
        let (user, rest) = match s.rfind('@') {
            Some(i) => (Some(Username::new(&s[..i])?), &s[i + 1..]),
            None => (None, s),
        };
        let (host, port) = if let Some(after) = rest.strip_prefix('[') {
            // [v6] or [v6]:port
            let close = after
                .find(']')
                .ok_or(ValidationError::InvalidChar { field: "hostname" })?;
            let host = &after[..close];
            let tail = &after[close + 1..];
            let port = match tail.strip_prefix(':') {
                Some(p) => parse_port(p)?,
                None if tail.is_empty() => Port::default(),
                None => return Err(ValidationError::InvalidChar { field: "hostname" }),
            };
            (host, port)
        } else if rest.matches(':').count() == 1 {
            let (h, p) = rest.split_once(':').unwrap_or((rest, ""));
            (h, parse_port(p)?)
        } else {
            // No colon, or a bare IPv6 literal (multiple colons, no port).
            (rest, Port::default())
        };
        Ok(Self {
            username: user,
            hostname: Hostname::new(host)?,
            port,
        })
    }
}

fn parse_port(p: &str) -> Result<Port, ValidationError> {
    p.parse::<u16>()
        .map_err(|_| ValidationError::InvalidPort)
        .and_then(Port::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> (Option<String>, String, u16) {
        let r = QuickConnect::parse(s).unwrap();
        (
            r.username.map(String::from),
            r.hostname.to_string(),
            r.port.get(),
        )
    }

    #[test]
    fn parses_forms() {
        assert_eq!(q("host"), (None, "host".into(), 22));
        assert_eq!(
            q("deploy@10.0.0.1"),
            (Some("deploy".into()), "10.0.0.1".into(), 22)
        );
        assert_eq!(
            q("deploy@h:2222"),
            (Some("deploy".into()), "h".into(), 2222)
        );
        assert_eq!(q("ssh://u@h:22"), (Some("u".into()), "h".into(), 22));
        assert_eq!(q("[::1]:2200"), (None, "::1".into(), 2200));
        assert_eq!(q("u@[fe80::1]"), (Some("u".into()), "fe80::1".into(), 22));
        assert_eq!(q("::1"), (None, "::1".into(), 22));
        assert_eq!(q("a@b@host"), (Some("a@b".into()), "host".into(), 22));
    }

    #[test]
    fn rejects_bad() {
        assert!(QuickConnect::parse("h:0").is_err());
        assert!(QuickConnect::parse("h:99999").is_err());
        assert!(QuickConnect::parse("h:abc").is_err());
        assert!(QuickConnect::parse("@h").is_err());
        assert!(QuickConnect::parse("-oProxyCommand=x").is_err());
        assert!(QuickConnect::parse("[::1").is_err());
        assert!(QuickConnect::parse("").is_err());
    }
}
