use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    Environment, Hostname, ItemId, Label, Newer, Port, Proxy, Tag, Username, ValidationError,
};

/// Maximum ProxyJump chain length.
pub const MAX_JUMP_HOSTS: usize = 8;

/// A connectable SSH host. Lives in the encrypted payload of a `Host` item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "HostRaw")]
pub struct Host {
    pub label: Label,
    pub hostname: Hostname,
    #[serde(default)]
    pub port: Port,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<Username>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ItemId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<Tag>,
    #[serde(default)]
    pub environment: Environment,
    /// The credential item used to authenticate, if any (otherwise: agent, then prompt).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<ItemId>,
    /// ProxyJump chain, first hop first. Each entry is another `Host` item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jump_hosts: Vec<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Allow remote OSC 52 clipboard writes. Strictly `false` by default (Threat Model T5).
    #[serde(default, skip_serializing_if = "is_false")]
    pub osc52_clipboard: bool,
    /// Override multi-line paste confirmation (`None` = auto: on in protected environments).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_multiline_paste: Option<bool>,
    /// Optional remote `tmux` session name to auto-attach on connect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_auto_attach: Option<String>,
    /// Prefer clean-room Mosh UDP transport over raw SSH when connecting.
    #[serde(default, skip_serializing_if = "is_false")]
    pub prefer_mosh: bool,
    /// Preferred terminal backend (`embedded`, `kitty`, `ghostty`, `wezterm`, `tmux`, `system`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_terminal: Option<String>,
    /// Typed into the shell after connecting. Not used with `tmux_auto_attach`, where it
    /// would land in whatever already runs there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_command: Option<String>,
    /// The system the server said it runs (`ubuntu`, `macos`), for its icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// The icon chosen for it, by its id in the app's list (`switch-l3`). An id an older version
    /// doesn't know is kept, and shown as the automatic icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Used for the first connection on the way to this host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<Proxy>,
    /// Sent to the shell. Servers ignore the names their `AcceptEnv` doesn't list.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// The device it is plugged into, such as a switch: another `Host` item. Only drawn, and
    /// never part of the way a connection takes; that is `jump_hosts`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink: Option<ItemId>,
    /// The port there, as it is written on the device (`Gi1/0/3`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uplink_port: Option<String>,
    /// More ways to the same machine, such as its address in the VPN. Same port, same host key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_addresses: Vec<Hostname>,
    #[serde(flatten)]
    pub newer: Newer,
}

/// Most addresses in [`Host::other_addresses`].
pub const MAX_OTHER_ADDRESSES: usize = 8;
const MAX_STARTUP_COMMAND: usize = 1024;
const MAX_ENV: usize = 32;
const MAX_ICON: usize = 40;
/// Longest name of a port in [`Host::uplink_port`].
pub const MAX_PORT_NAME: usize = 64;

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(v: &bool) -> bool {
    !*v
}

impl Host {
    /// Every address of this machine, the main one first.
    pub fn addresses(&self) -> impl Iterator<Item = &Hostname> {
        std::iter::once(&self.hostname).chain(&self.other_addresses)
    }

    /// A host with defaults for everything but the label and hostname.
    #[must_use]
    pub fn new(label: Label, hostname: Hostname) -> Self {
        Self {
            label,
            hostname,
            port: Port::default(),
            username: None,
            group: None,
            tags: BTreeSet::new(),
            environment: Environment::None,
            credential: None,
            jump_hosts: Vec::new(),
            notes: None,
            osc52_clipboard: false,
            confirm_multiline_paste: None,
            tmux_auto_attach: None,
            prefer_mosh: false,
            preferred_terminal: None,
            startup_command: None,
            os: None,
            icon: None,
            proxy: None,
            env: BTreeMap::new(),
            uplink: None,
            uplink_port: None,
            other_addresses: Vec::new(),
            newer: Newer::default(),
        }
    }

    /// Whether the UI should require confirmation before pasting multi-line text.
    /// Defaults to `true` in protected environments unless explicitly overridden.
    #[must_use]
    pub fn should_confirm_multiline_paste(&self) -> bool {
        self.confirm_multiline_paste
            .unwrap_or_else(|| self.environment.is_protected())
    }

    /// Cross-field rules that the field newtypes cannot express.
    ///
    /// # Errors
    /// Too many or duplicate jump hosts.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.jump_hosts.len() > MAX_JUMP_HOSTS {
            return Err(ValidationError::TooManyJumpHosts {
                max: MAX_JUMP_HOSTS,
            });
        }
        let unique: BTreeSet<_> = self.jump_hosts.iter().collect();
        if unique.len() != self.jump_hosts.len() {
            return Err(ValidationError::DuplicateJumpHost);
        }
        if let Some(n) = &self.notes
            && n.len() > 16 * 1024
        {
            return Err(ValidationError::TooLong {
                field: "notes",
                max: 16 * 1024,
            });
        }
        if let Some(i) = &self.icon {
            if i.len() > MAX_ICON {
                return Err(ValidationError::TooLong {
                    field: "icon",
                    max: MAX_ICON,
                });
            }
            // An id and never an address or a picture.
            if i.is_empty()
                || !i
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err(ValidationError::InvalidChar { field: "icon" });
            }
        }
        if let Some(c) = &self.startup_command {
            if c.len() > MAX_STARTUP_COMMAND {
                return Err(ValidationError::TooLong {
                    field: "startup command",
                    max: MAX_STARTUP_COMMAND,
                });
            }
            // It is typed into a shell: a line break would run more than what is shown.
            if c.chars().any(char::is_control) {
                return Err(ValidationError::InvalidChar {
                    field: "startup command",
                });
            }
        }
        if let Some(p) = &self.uplink_port {
            if p.len() > MAX_PORT_NAME {
                return Err(ValidationError::TooLong {
                    field: "port on the device",
                    max: MAX_PORT_NAME,
                });
            }
            if p.is_empty() || p.chars().any(char::is_control) {
                return Err(ValidationError::InvalidChar {
                    field: "port on the device",
                });
            }
        }
        if self.other_addresses.len() > MAX_OTHER_ADDRESSES {
            return Err(ValidationError::TooLong {
                field: "other addresses",
                max: MAX_OTHER_ADDRESSES,
            });
        }
        if self.env.len() > MAX_ENV {
            return Err(ValidationError::TooLong {
                field: "variables",
                max: MAX_ENV,
            });
        }
        for (name, value) in &self.env {
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
            if name.is_empty()
                || name.starts_with(|c: char| c.is_ascii_digit())
                || !name.chars().all(plain)
                || value.chars().any(char::is_control)
            {
                return Err(ValidationError::InvalidChar { field: "variable" });
            }
            if name.len() > 128 || value.len() > MAX_STARTUP_COMMAND {
                return Err(ValidationError::TooLong {
                    field: "variable",
                    max: MAX_STARTUP_COMMAND,
                });
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct HostRaw {
    label: Label,
    hostname: Hostname,
    #[serde(default)]
    port: Port,
    #[serde(default)]
    username: Option<Username>,
    #[serde(default)]
    group: Option<ItemId>,
    #[serde(default)]
    tags: BTreeSet<Tag>,
    #[serde(default)]
    environment: Environment,
    #[serde(default)]
    credential: Option<ItemId>,
    #[serde(default)]
    jump_hosts: Vec<ItemId>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    osc52_clipboard: bool,
    #[serde(default)]
    confirm_multiline_paste: Option<bool>,
    #[serde(default)]
    tmux_auto_attach: Option<String>,
    #[serde(default)]
    prefer_mosh: bool,
    #[serde(default)]
    preferred_terminal: Option<String>,
    #[serde(default)]
    startup_command: Option<String>,
    #[serde(default)]
    os: Option<String>,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    proxy: Option<Proxy>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    uplink: Option<ItemId>,
    #[serde(default)]
    uplink_port: Option<String>,
    #[serde(default)]
    other_addresses: Vec<Hostname>,
    #[serde(flatten)]
    newer: Newer,
}

impl TryFrom<HostRaw> for Host {
    type Error = ValidationError;
    fn try_from(r: HostRaw) -> Result<Self, Self::Error> {
        let h = Host {
            label: r.label,
            hostname: r.hostname,
            port: r.port,
            username: r.username,
            group: r.group,
            tags: r.tags,
            environment: r.environment,
            credential: r.credential,
            jump_hosts: r.jump_hosts,
            notes: r.notes,
            osc52_clipboard: r.osc52_clipboard,
            confirm_multiline_paste: r.confirm_multiline_paste,
            tmux_auto_attach: r.tmux_auto_attach,
            prefer_mosh: r.prefer_mosh,
            preferred_terminal: r.preferred_terminal,
            startup_command: r.startup_command,
            os: r.os,
            icon: r.icon,
            proxy: r.proxy,
            env: r.env,
            uplink: r.uplink,
            uplink_port: r.uplink_port,
            other_addresses: r.other_addresses,
            newer: r.newer,
        };
        h.validate()?;
        Ok(h)
    }
}

/// The proxy for the first connection on the way to `host`: the one of its first jump host,
/// or its own.
pub fn first_proxy(host: &Host, find: impl Fn(ItemId) -> Option<Host>) -> Option<Proxy> {
    let mut first = host.clone();
    // Hosts can point at each other in a circle. Connecting reports that; this only must end.
    for _ in 0..MAX_JUMP_HOSTS {
        match first.jump_hosts.first().and_then(|id| find(*id)) {
            Some(jump) => first = jump,
            None => break,
        }
    }
    first.proxy.or_else(|| host.proxy.clone())
}

/// A folder for hosts. Groups nest via `parent`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub label: Label,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<ItemId>,
    /// For hosts in it that have no username of their own. The same goes for the next two.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<Username>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub jump_hosts: Vec<ItemId>,
    #[serde(flatten)]
    pub newer: Newer,
}

impl Group {
    /// A group that only sorts, until it is given something for its hosts.
    #[must_use]
    pub fn new(label: Label) -> Self {
        Self {
            label,
            parent: None,
            username: None,
            credential: None,
            jump_hosts: Vec::new(),
            newer: Newer::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> Host {
        Host::new(
            Label::new("web").unwrap(),
            Hostname::new("10.0.1.5").unwrap(),
        )
    }

    #[test]
    fn variables_have_plain_names_and_one_line_values() {
        let with = |k: &str, v: &str| {
            let mut h = host();
            h.env.insert(k.into(), v.into());
            h.validate()
        };
        assert!(with("LC_THEME", "dark mode=\"1\"").is_ok());
        for (k, v) in [
            ("", "x"),
            ("1A", "x"),
            ("A B", "x"),
            ("A=B", "x"),
            ("A", "x\ny"),
        ] {
            assert!(with(k, v).is_err(), "{k}={v}");
        }
    }

    #[test]
    fn the_proxy_belongs_to_the_first_connection() {
        let (a, b) = (ItemId::new(), ItemId::new());
        let (mut target, mut jump, mut outer) = (host(), host(), host());
        target.jump_hosts = vec![a];
        jump.jump_hosts = vec![b];
        target.proxy = Some("http://near:1".parse().unwrap());
        let of = |t: &Host, j: &Host, o: &Host| {
            first_proxy(t, |id| Some(if id == a { j } else { o }.clone())).map(|p| p.to_string())
        };
        assert_eq!(of(&target, &jump, &outer).unwrap(), "http://near:1");
        outer.proxy = Some("socks5://far:2".parse().unwrap());
        assert_eq!(of(&target, &jump, &outer).unwrap(), "socks5://far:2");
        // A circle ends.
        outer.jump_hosts = vec![a];
        of(&target, &jump, &outer);

        let json = serde_json::to_string(&target).unwrap();
        assert!(json.contains(r#""proxy":"http://near:1""#));
        assert_eq!(serde_json::from_str::<Host>(&json).unwrap(), target);
    }

    #[test]
    fn a_startup_command_is_one_line() {
        let mut h = host();
        h.startup_command = Some("cd /srv && exec zsh".into());
        h.os = Some("ubuntu".into());
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Host>(&json).unwrap(), h);
        for bad in ["ls\nrm x", "ls\r", "\u{1b}[A", &"a".repeat(2000)] {
            h.startup_command = Some(bad.into());
            assert!(h.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_icon_is_an_id_and_nothing_else() {
        let mut h = host();
        h.icon = Some("switch-l3".into());
        assert!(h.validate().is_ok());
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Host>(&json).unwrap(), h);
        for bad in ["", "https://x.test/a.svg", "Router", "a b", &"a".repeat(41)] {
            h.icon = Some(bad.into());
            assert!(h.validate().is_err(), "{bad:?}");
        }
        // A vault from before icons could be chosen.
        assert!(
            serde_json::from_str::<Host>(r#"{"label":"a","hostname":"b"}"#)
                .is_ok_and(|h| h.icon.is_none())
        );
    }

    #[test]
    fn other_addresses_are_kept_and_limited() {
        let mut h = host();
        h.other_addresses = vec![Hostname::new("100.64.0.7").unwrap()];
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Host>(&json).unwrap(), h);
        assert!(h.addresses().eq([&h.hostname, &h.other_addresses[0]]));
        h.other_addresses = vec![h.hostname.clone(); 9];
        assert!(h.validate().is_err());
    }

    #[test]
    fn a_place_in_the_network_is_a_device_and_a_port() {
        let mut h = host();
        h.uplink = Some(ItemId::new());
        h.uplink_port = Some("Gi1/0/3".into());
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Host>(&json).unwrap(), h);
        for bad in ["", "a\nb", "\u{1b}[31m", &"a".repeat(65)] {
            h.uplink_port = Some(bad.into());
            assert!(h.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn serde_round_trip_full() {
        let mut h = host();
        h.port = Port::new(2222).unwrap();
        h.username = Some(Username::new("deploy").unwrap());
        h.tags.insert(Tag::new("web").unwrap());
        h.environment = Environment::Prod;
        h.credential = Some(ItemId::new());
        h.jump_hosts = vec![ItemId::new(), ItemId::new()];
        h.notes = Some("rack 4".into());
        let json = serde_json::to_string(&h).unwrap();
        assert_eq!(serde_json::from_str::<Host>(&json).unwrap(), h);
    }

    #[test]
    fn minimal_json_uses_defaults() {
        let h: Host = serde_json::from_str(r#"{"label":"a","hostname":"a.example"}"#).unwrap();
        assert_eq!(h.port.get(), 22);
        assert_eq!(h.environment, Environment::None);
        assert!(h.jump_hosts.is_empty());
    }

    #[test]
    fn rejects_duplicate_and_too_many_jumps() {
        let mut h = host();
        let j = ItemId::new();
        h.jump_hosts = vec![j, j];
        assert_eq!(h.validate(), Err(ValidationError::DuplicateJumpHost));
        let json = serde_json::to_string(&h).unwrap();
        assert!(serde_json::from_str::<Host>(&json).is_err());

        h.jump_hosts = (0..=MAX_JUMP_HOSTS).map(|_| ItemId::new()).collect();
        assert!(matches!(
            h.validate(),
            Err(ValidationError::TooManyJumpHosts { .. })
        ));
    }

    #[test]
    fn rejects_invalid_field_in_json() {
        let r = serde_json::from_str::<Host>(r#"{"label":"a","hostname":"-x"}"#);
        assert!(r.is_err());
        let r = serde_json::from_str::<Host>(r#"{"label":"a","hostname":"a","port":0}"#);
        assert!(r.is_err());
    }
}
