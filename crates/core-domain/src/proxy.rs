use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

use crate::{Hostname, Port, ValidationError};

/// How to speak to a proxy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyKind {
    Socks5,
    Http,
}

/// A proxy on the way to a host, written `socks5://proxy:1080` or `http://proxy:3128`.
/// It never holds a password: hosts are shown in the UI, credentials are not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: Hostname,
    pub port: Port,
}

impl FromStr for Proxy {
    type Err = ValidationError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = ValidationError::InvalidChar { field: "proxy" };
        let (scheme, rest) = s.trim().split_once("://").ok_or(bad.clone())?;
        let (kind, default) = match scheme.to_ascii_lowercase().as_str() {
            "socks5" | "socks5h" | "socks" => (ProxyKind::Socks5, 1080),
            "http" => (ProxyKind::Http, 8080),
            _ => return Err(bad),
        };
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        // A name and password would be stored and shown in the clear.
        if rest.contains(['@', '/', '?', '#']) {
            return Err(bad);
        }
        let (host, port) = if let Some(v6) = rest.strip_prefix('[') {
            let (host, after) = v6.split_once(']').ok_or(bad.clone())?;
            match after.strip_prefix(':') {
                Some(p) => (host, Some(p)),
                None if after.is_empty() => (host, None),
                None => return Err(bad),
            }
        } else {
            match rest.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (rest, None),
            }
        };
        let port = match port {
            Some(p) => p.parse().map_err(|_| bad)?,
            None => default,
        };
        Ok(Self {
            kind,
            host: Hostname::new(host)?,
            port: Port::new(port)?,
        })
    }
}

impl fmt::Display for Proxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = match self.kind {
            ProxyKind::Socks5 => "socks5",
            ProxyKind::Http => "http",
        };
        let (host, port) = (self.host.as_str(), self.port.get());
        if host.contains(':') {
            write!(f, "{scheme}://[{host}]:{port}")
        } else {
            write!(f, "{scheme}://{host}:{port}")
        }
    }
}

impl TryFrom<String> for Proxy {
    type Error = ValidationError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse()
    }
}

impl From<Proxy> for String {
    fn from(p: Proxy) -> Self {
        p.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_write_and_refuses_passwords() {
        for (text, shown) in [
            ("socks5://proxy:9050", "socks5://proxy:9050"),
            ("SOCKS5H://127.0.0.1", "socks5://127.0.0.1:1080"),
            (" http://proxy.corp:3128/ ", "http://proxy.corp:3128"),
            ("socks5://[::1]:1080", "socks5://[::1]:1080"),
        ] {
            assert_eq!(text.parse::<Proxy>().unwrap().to_string(), shown);
        }
        for bad in [
            "proxy:1080",
            "https://proxy:1",
            "socks4://proxy:1",
            "http://me:secret@proxy:1",
            "http://proxy:0",
            "http://proxy:99999",
            "http://proxy/path",
            "http://",
            "http://[::1",
            "http://[::1]x",
        ] {
            assert!(bad.parse::<Proxy>().is_err(), "{bad}");
        }
    }
}
