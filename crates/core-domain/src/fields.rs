use std::fmt;
use std::num::NonZeroU16;

use serde::{Deserialize, Serialize};

use crate::ValidationError;

fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

macro_rules! string_newtype {
    ($(#[$doc:meta])* $name:ident, $validate:path) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// Validate and construct.
            ///
            /// # Errors
            /// Returns a [`ValidationError`] describing the first rule that failed.
            pub fn new(s: impl Into<String>) -> Result<Self, ValidationError> {
                $validate(s.into()).map(Self)
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = ValidationError;
            fn try_from(s: String) -> Result<Self, Self::Error> {
                Self::new(s)
            }
        }

        impl From<$name> for String {
            fn from(v: $name) -> String {
                v.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{:?}", self.0)
            }
        }
    };
}

fn validate_label(s: String) -> Result<String, ValidationError> {
    const F: &str = "label";
    let t = s.trim();
    if t.is_empty() {
        return Err(ValidationError::Empty { field: F });
    }
    if t.chars().count() > Label::MAX {
        return Err(ValidationError::TooLong {
            field: F,
            max: Label::MAX,
        });
    }
    if has_control(t) {
        return Err(ValidationError::InvalidChar { field: F });
    }
    Ok(t.to_owned())
}

fn validate_hostname(s: String) -> Result<String, ValidationError> {
    const F: &str = "hostname";
    let t = s.trim();
    if t.is_empty() {
        return Err(ValidationError::Empty { field: F });
    }
    if t.len() > Hostname::MAX {
        return Err(ValidationError::TooLong {
            field: F,
            max: Hostname::MAX,
        });
    }
    // A leading dash could be read as an option by external tools (ssh, kitty).
    if t.starts_with('-') {
        return Err(ValidationError::LeadingDash { field: F });
    }
    // DNS names, IPv4, IPv6 (optionally bracketed, with a %zone). IDNs must be punycode.
    let ok = t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']' | '%'));
    if !ok {
        return Err(ValidationError::InvalidChar { field: F });
    }
    Ok(t.to_owned())
}

fn validate_username(s: String) -> Result<String, ValidationError> {
    const F: &str = "username";
    if s.is_empty() {
        return Err(ValidationError::Empty { field: F });
    }
    if s.len() > Username::MAX {
        return Err(ValidationError::TooLong {
            field: F,
            max: Username::MAX,
        });
    }
    if s.starts_with('-') {
        return Err(ValidationError::LeadingDash { field: F });
    }
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ValidationError::InvalidChar { field: F });
    }
    Ok(s)
}

fn validate_tag(s: String) -> Result<String, ValidationError> {
    const F: &str = "tag";
    let t = s.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Err(ValidationError::Empty { field: F });
    }
    if t.len() > Tag::MAX {
        return Err(ValidationError::TooLong {
            field: F,
            max: Tag::MAX,
        });
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
    {
        return Err(ValidationError::InvalidChar { field: F });
    }
    Ok(t)
}

string_newtype!(
    /// A human-readable name (host label, group, vault, credential). Trimmed, 1–128 chars.
    Label,
    validate_label
);
string_newtype!(
    /// A DNS name or IP literal. ASCII only (IDNs as punycode), no leading `-`.
    Hostname,
    validate_hostname
);
string_newtype!(
    /// A remote login name. No whitespace or control chars, no leading `-`.
    Username,
    validate_username
);
string_newtype!(
    /// A lowercase tag: `[a-z0-9-_:.]`, 1–32 chars. Input is lowercased.
    Tag,
    validate_tag
);

impl Label {
    pub const MAX: usize = 128;
}
impl Hostname {
    pub const MAX: usize = 253;
}
impl Username {
    pub const MAX: usize = 256;
}
impl Tag {
    pub const MAX: usize = 32;
}

/// A TCP port, 1–65535. Defaults to 22.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Port(NonZeroU16);

impl Port {
    pub const SSH: Port = Port(NonZeroU16::MIN.saturating_add(21));

    /// # Errors
    /// Returns [`ValidationError::InvalidPort`] for 0.
    pub fn new(p: u16) -> Result<Self, ValidationError> {
        NonZeroU16::new(p)
            .map(Self)
            .ok_or(ValidationError::InvalidPort)
    }

    #[must_use]
    pub fn get(self) -> u16 {
        self.0.get()
    }
}

impl Default for Port {
    fn default() -> Self {
        Self::SSH
    }
}

impl TryFrom<u16> for Port {
    type Error = ValidationError;
    fn try_from(p: u16) -> Result<Self, Self::Error> {
        Self::new(p)
    }
}

impl From<Port> for u16 {
    fn from(p: Port) -> u16 {
        p.get()
    }
}

impl fmt::Display for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Debug for Port {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Deployment environment. Drives the tab color and the production guards.
///
/// A custom environment is stored whole with each host rather than by reference, so its
/// guard can't get lost when a host is synced or exported without the definition.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(from = "EnvironmentRepr", into = "EnvironmentRepr")]
pub enum Environment {
    #[default]
    None,
    Dev,
    Staging,
    Prod,
    Custom(CustomEnvironment),
}

impl Environment {
    /// Whether the production guards apply: paste confirmation, warnings, loud colors.
    #[must_use]
    pub fn is_protected(&self) -> bool {
        match self {
            Self::Prod => true,
            Self::Custom(c) => c.protected,
            Self::None | Self::Dev | Self::Staging => false,
        }
    }

    /// `#rrggbb` for a tab in another terminal. `None` where nothing needs attention.
    #[must_use]
    pub fn tab_color(&self) -> Option<String> {
        match self {
            Self::None | Self::Dev => None,
            Self::Staging => Some("#7255c8".to_owned()),
            Self::Prod => Some("#c4352f".to_owned()),
            Self::Custom(c) => Some(c.color.clone()),
        }
    }

    /// The name to show, or `None` for [`Environment::None`].
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::Dev => Some("dev"),
            Self::Staging => Some("staging"),
            Self::Prod => Some("prod"),
            Self::Custom(c) => Some(&c.name),
        }
    }
}

/// An environment the user made up, such as "homelab" or "client-a".
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(try_from = "CustomEnvironmentRaw")]
pub struct CustomEnvironment {
    name: String,
    color: String,
    protected: bool,
}

impl CustomEnvironment {
    pub const MAX_NAME: usize = 24;

    /// `color` is `#rrggbb`.
    ///
    /// # Errors
    /// The name is empty, too long, has control characters or is a built-in name, or the
    /// color is not `#rrggbb`.
    pub fn new(name: &str, color: &str, protected: bool) -> Result<Self, ValidationError> {
        const FIELD: &str = "environment";
        let name = name.trim();
        if name.is_empty() {
            return Err(ValidationError::Empty { field: FIELD });
        }
        if name.chars().count() > Self::MAX_NAME {
            return Err(ValidationError::TooLong {
                field: FIELD,
                max: Self::MAX_NAME,
            });
        }
        let builtin = ["none", "dev", "staging", "prod"];
        if name.chars().any(char::is_control)
            || builtin.iter().any(|b| b.eq_ignore_ascii_case(name))
        {
            return Err(ValidationError::InvalidChar { field: FIELD });
        }
        let hex = color.strip_prefix('#').unwrap_or_default();
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ValidationError::InvalidChar {
                field: "environment color",
            });
        }
        Ok(Self {
            name: name.to_owned(),
            color: color.to_ascii_lowercase(),
            protected,
        })
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn color(&self) -> &str {
        &self.color
    }
}

#[derive(Deserialize)]
struct CustomEnvironmentRaw {
    name: String,
    color: String,
    #[serde(default)]
    protected: bool,
}

impl TryFrom<CustomEnvironmentRaw> for CustomEnvironment {
    type Error = ValidationError;
    fn try_from(r: CustomEnvironmentRaw) -> Result<Self, Self::Error> {
        Self::new(&r.name, &r.color, r.protected)
    }
}

/// On disk: `"prod"` for the built-in ones, an object for a custom one.
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged)]
enum EnvironmentRepr {
    BuiltIn(BuiltIn),
    Custom(CustomEnvironment),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum BuiltIn {
    None,
    Dev,
    Staging,
    Prod,
}

impl From<EnvironmentRepr> for Environment {
    fn from(r: EnvironmentRepr) -> Self {
        match r {
            EnvironmentRepr::BuiltIn(BuiltIn::None) => Self::None,
            EnvironmentRepr::BuiltIn(BuiltIn::Dev) => Self::Dev,
            EnvironmentRepr::BuiltIn(BuiltIn::Staging) => Self::Staging,
            EnvironmentRepr::BuiltIn(BuiltIn::Prod) => Self::Prod,
            EnvironmentRepr::Custom(c) => Self::Custom(c),
        }
    }
}

impl From<Environment> for EnvironmentRepr {
    fn from(e: Environment) -> Self {
        match e {
            Environment::None => Self::BuiltIn(BuiltIn::None),
            Environment::Dev => Self::BuiltIn(BuiltIn::Dev),
            Environment::Staging => Self::BuiltIn(BuiltIn::Staging),
            Environment::Prod => Self::BuiltIn(BuiltIn::Prod),
            Environment::Custom(c) => Self::Custom(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_trims_and_rejects_empty_and_control() {
        assert_eq!(Label::new("  prod web ").unwrap().as_str(), "prod web");
        assert!(matches!(
            Label::new("   "),
            Err(ValidationError::Empty { .. })
        ));
        assert!(matches!(
            Label::new("a\u{7}b"),
            Err(ValidationError::InvalidChar { .. })
        ));
        assert!(Label::new("x".repeat(128)).is_ok());
        assert!(matches!(
            Label::new("x".repeat(129)),
            Err(ValidationError::TooLong { .. })
        ));
        assert!(Label::new("Сервер 🚀").is_ok());
    }

    #[test]
    fn hostname_rules() {
        for ok in [
            "example.com",
            "10.0.1.5",
            "::1",
            "[fe80::1%eth0]",
            "my_host-1",
        ] {
            assert!(Hostname::new(ok).is_ok(), "{ok}");
        }
        assert!(matches!(
            Hostname::new("-oProxyCommand=x"),
            Err(ValidationError::LeadingDash { .. })
        ));
        assert!(matches!(
            Hostname::new("a b"),
            Err(ValidationError::InvalidChar { .. })
        ));
        assert!(matches!(
            Hostname::new("bücher.de"),
            Err(ValidationError::InvalidChar { .. })
        ));
        assert!(matches!(
            Hostname::new("h;rm"),
            Err(ValidationError::InvalidChar { .. })
        ));
        assert!(matches!(
            Hostname::new(""),
            Err(ValidationError::Empty { .. })
        ));
        assert!(matches!(
            Hostname::new("a".repeat(254)),
            Err(ValidationError::TooLong { .. })
        ));
    }

    #[test]
    fn username_rules() {
        assert!(Username::new("deploy").is_ok());
        assert!(Username::new("alice@corp.example").is_ok());
        assert!(matches!(
            Username::new("-l"),
            Err(ValidationError::LeadingDash { .. })
        ));
        assert!(matches!(
            Username::new("a b"),
            Err(ValidationError::InvalidChar { .. })
        ));
        assert!(matches!(
            Username::new(""),
            Err(ValidationError::Empty { .. })
        ));
    }

    #[test]
    fn tag_lowercases() {
        assert_eq!(Tag::new("Web-Tier").unwrap().as_str(), "web-tier");
        assert!(Tag::new("team:infra").is_ok());
        assert!(matches!(
            Tag::new("a b"),
            Err(ValidationError::InvalidChar { .. })
        ));
    }

    #[test]
    fn port_rules() {
        assert_eq!(Port::default().get(), 22);
        assert_eq!(Port::SSH.get(), 22);
        assert!(matches!(Port::new(0), Err(ValidationError::InvalidPort)));
        assert_eq!(Port::new(65535).unwrap().get(), 65535);
        assert!(serde_json::from_str::<Port>("0").is_err());
        assert_eq!(serde_json::from_str::<Port>("2222").unwrap().get(), 2222);
    }

    #[test]
    fn deserialization_validates() {
        assert!(serde_json::from_str::<Hostname>("\"-bad\"").is_err());
        assert!(serde_json::from_str::<Label>("\"\"").is_err());
    }

    #[test]
    fn environment_serde_and_prod() {
        assert_eq!(
            serde_json::to_string(&Environment::Prod).unwrap(),
            "\"prod\""
        );
        assert!(Environment::Prod.is_protected());
        assert!(!Environment::Staging.is_protected());
    }

    #[test]
    fn custom_environment_round_trips_and_keeps_its_guard() {
        let json = r##"{"name":"client-a","color":"#FF8800","protected":true}"##;
        let env: Environment = serde_json::from_str(json).unwrap();
        assert!(env.is_protected());
        assert_eq!(env.name(), Some("client-a"));
        let back = serde_json::to_string(&env).unwrap();
        assert_eq!(back, json.to_lowercase());
        assert_eq!(serde_json::from_str::<Environment>(&back).unwrap(), env);
        assert_eq!(
            serde_json::from_str::<Environment>("\"prod\"").unwrap(),
            Environment::Prod
        );
    }

    #[test]
    fn custom_environment_rejects_bad_names_and_colors() {
        for (name, color) in [
            ("", "#ff8800"),
            ("  ", "#ff8800"),
            ("Prod", "#ff8800"),
            ("a\nb", "#ff8800"),
            ("homelab", "red"),
            ("homelab", "#ff88"),
            ("homelab", "#ff8800;x"),
        ] {
            assert!(
                CustomEnvironment::new(name, color, false).is_err(),
                "{name:?} {color:?}"
            );
        }
        assert!(CustomEnvironment::new(&"x".repeat(25), "#ff8800", false).is_err());
    }
}
