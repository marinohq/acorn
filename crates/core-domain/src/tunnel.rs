use serde::{Deserialize, Serialize};

use crate::{Hostname, ItemId, Label, Newer, Port, ValidationError};

/// Direction and endpoints of an SSH port-forwarding tunnel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TunnelKind {
    /// Local port forward (`ssh -L bind_host:bind_port:target_host:target_port`).
    Local {
        bind_host: Hostname,
        bind_port: Port,
        target_host: Hostname,
        target_port: Port,
    },
    /// Remote port forward (`ssh -R bind_host:bind_port:target_host:target_port`).
    Remote {
        bind_host: Hostname,
        bind_port: Port,
        target_host: Hostname,
        target_port: Port,
    },
    /// Dynamic SOCKS5 proxy (`ssh -D bind_host:bind_port`).
    Dynamic {
        bind_host: Hostname,
        bind_port: Port,
    },
}

impl TunnelKind {
    /// Short human-readable flag-style summary (e.g. `-L 127.0.0.1:5432 -> db.internal:5432`).
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::Local {
                bind_host,
                bind_port,
                target_host,
                target_port,
            } => format!("-L {bind_host}:{bind_port} -> {target_host}:{target_port}"),
            Self::Remote {
                bind_host,
                bind_port,
                target_host,
                target_port,
            } => format!("-R {bind_host}:{bind_port} -> {target_host}:{target_port}"),
            Self::Dynamic {
                bind_host,
                bind_port,
            } => format!("-D {bind_host}:{bind_port} (SOCKS5)"),
        }
    }
}

/// A saved SSH port-forwarding configuration associated with a vault [`crate::Host`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TunnelRaw")]
pub struct Tunnel {
    pub label: Label,
    /// The vault `Host` item through which this tunnel is established.
    pub host_id: ItemId,
    pub kind: TunnelKind,
    /// Automatically start this tunnel when connecting to `host_id`.
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(flatten)]
    pub newer: Newer,
}

impl Tunnel {
    /// Construct a new tunnel configuration.
    #[must_use]
    pub fn new(label: Label, host_id: ItemId, kind: TunnelKind) -> Self {
        Self {
            label,
            host_id,
            kind,
            auto_start: false,
            notes: None,
            newer: Newer::default(),
        }
    }

    /// Validate cross-field limits.
    ///
    /// # Errors
    /// Returns [`ValidationError::TooLong`] if notes exceed 4 KiB.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if let Some(n) = &self.notes
            && n.len() > 4 * 1024
        {
            return Err(ValidationError::TooLong {
                field: "notes",
                max: 4 * 1024,
            });
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct TunnelRaw {
    label: Label,
    host_id: ItemId,
    kind: TunnelKind,
    #[serde(default)]
    auto_start: bool,
    #[serde(default)]
    notes: Option<String>,
    #[serde(flatten)]
    newer: Newer,
}

impl TryFrom<TunnelRaw> for Tunnel {
    type Error = ValidationError;
    fn try_from(r: TunnelRaw) -> Result<Self, Self::Error> {
        let t = Self {
            label: r.label,
            host_id: r.host_id,
            kind: r.kind,
            auto_start: r.auto_start,
            notes: r.notes,
            newer: r.newer,
        };
        t.validate()?;
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnel_round_trip_and_summary() {
        let local = Tunnel::new(
            Label::new("Prod Postgres").unwrap(),
            ItemId::new(),
            TunnelKind::Local {
                bind_host: Hostname::new("127.0.0.1").unwrap(),
                bind_port: Port::new(5432).unwrap(),
                target_host: Hostname::new("db.internal").unwrap(),
                target_port: Port::new(5432).unwrap(),
            },
        );
        assert_eq!(
            local.kind.summary(),
            "-L 127.0.0.1:5432 -> db.internal:5432"
        );
        let json = serde_json::to_string(&local).unwrap();
        assert_eq!(serde_json::from_str::<Tunnel>(&json).unwrap(), local);

        let socks = Tunnel::new(
            Label::new("Bastion SOCKS").unwrap(),
            ItemId::new(),
            TunnelKind::Dynamic {
                bind_host: Hostname::new("127.0.0.1").unwrap(),
                bind_port: Port::new(1080).unwrap(),
            },
        );
        assert_eq!(socks.kind.summary(), "-D 127.0.0.1:1080 (SOCKS5)");
    }
}
