use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{Label, Newer, Tag, ValidationError};

/// Maximum length of a snippet command template (32 KiB).
pub const MAX_SNIPPET_COMMAND_LEN: usize = 32 * 1024;
/// Maximum length of a snippet description (1 KiB).
pub const MAX_SNIPPET_DESC_LEN: usize = 1024;

/// A reusable, optionally parameterized command template.
///
/// Placeholders use double-brace syntax: `{{variable_name}}` where variable names
/// consist of ASCII alphanumerics, `_`, or `-`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SnippetRaw")]
pub struct Snippet {
    pub label: Label,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub tags: BTreeSet<Tag>,
    /// When `false` (default), running the snippet pastes it into the terminal without
    /// appending a newline so the user can review before executing.
    #[serde(default)]
    pub auto_execute: bool,
    #[serde(flatten)]
    pub newer: Newer,
}

impl Snippet {
    /// Construct and validate a new snippet.
    ///
    /// # Errors
    /// Returns [`ValidationError`] if `command` is empty or exceeds [`MAX_SNIPPET_COMMAND_LEN`].
    pub fn new(label: Label, command: impl Into<String>) -> Result<Self, ValidationError> {
        let s = Self {
            label,
            command: command.into(),
            description: None,
            tags: BTreeSet::new(),
            auto_execute: false,
            newer: Newer::default(),
        };
        s.validate()?;
        Ok(s)
    }

    /// Validate length and non-empty constraints.
    ///
    /// # Errors
    /// Returns [`ValidationError`] on empty command or excessive lengths.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.command.trim().is_empty() {
            return Err(ValidationError::Empty { field: "command" });
        }
        if self.command.len() > MAX_SNIPPET_COMMAND_LEN {
            return Err(ValidationError::TooLong {
                field: "command",
                max: MAX_SNIPPET_COMMAND_LEN,
            });
        }
        if let Some(desc) = &self.description
            && desc.len() > MAX_SNIPPET_DESC_LEN
        {
            return Err(ValidationError::TooLong {
                field: "description",
                max: MAX_SNIPPET_DESC_LEN,
            });
        }
        Ok(())
    }

    /// Extract unique `{{var}}` placeholder names in order of first appearance.
    #[must_use]
    pub fn placeholders(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let bytes = self.command.as_bytes();
        let mut i = 0;
        while i + 3 < bytes.len() {
            if bytes[i] == b'{' && bytes[i + 1] == b'{' {
                let start = i + 2;
                if let Some(rel_end) = self.command[start..].find("}}") {
                    let name = self.command[start..start + rel_end].trim();
                    if is_valid_var_name(name) && seen.insert(name.to_owned()) {
                        out.push(name.to_owned());
                    }
                    i = start + rel_end + 2;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    /// Render the snippet command by substituting all `{{var}}` placeholders.
    ///
    /// # Errors
    /// Returns [`ValidationError::MissingTemplateVar`] if any placeholder has no supplied value.
    pub fn render(&self, values: &BTreeMap<String, String>) -> Result<String, ValidationError> {
        let mut out = String::with_capacity(self.command.len());
        let bytes = self.command.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if i + 3 < bytes.len()
                && bytes[i] == b'{'
                && bytes[i + 1] == b'{'
                && let Some(rel_end) = self.command[i + 2..].find("}}")
            {
                let raw_name = &self.command[i + 2..i + 2 + rel_end];
                let name = raw_name.trim();
                if is_valid_var_name(name) {
                    let val =
                        values
                            .get(name)
                            .ok_or_else(|| ValidationError::MissingTemplateVar {
                                name: name.to_owned(),
                            })?;
                    out.push_str(val);
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
            let ch = self.command[i..].chars().next().unwrap_or_default();
            out.push(ch);
            i += ch.len_utf8();
        }
        Ok(out)
    }
}

fn is_valid_var_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[derive(Deserialize)]
struct SnippetRaw {
    label: Label,
    command: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    tags: BTreeSet<Tag>,
    #[serde(default)]
    auto_execute: bool,
    #[serde(flatten)]
    newer: Newer,
}

impl TryFrom<SnippetRaw> for Snippet {
    type Error = ValidationError;
    fn try_from(r: SnippetRaw) -> Result<Self, Self::Error> {
        let s = Self {
            label: r.label,
            command: r.command,
            description: r.description,
            tags: r.tags,
            auto_execute: r.auto_execute,
            newer: r.newer,
        };
        s.validate()?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_renders_placeholders() {
        let s = Snippet::new(
            Label::new("journalctl").unwrap(),
            "journalctl -u {{service}} -n {{lines}} --since '{{since}}' && echo {{service}}",
        )
        .unwrap();
        assert_eq!(s.placeholders(), vec!["service", "lines", "since"]);

        let mut vals = BTreeMap::new();
        vals.insert("service".into(), "nginx".into());
        vals.insert("lines".into(), "100".into());
        assert_eq!(
            s.render(&vals),
            Err(ValidationError::MissingTemplateVar {
                name: "since".into()
            })
        );

        vals.insert("since".into(), "1h ago".into());
        assert_eq!(
            s.render(&vals).unwrap(),
            "journalctl -u nginx -n 100 --since '1h ago' && echo nginx"
        );
    }

    #[test]
    fn rejects_empty_command_and_roundtrips() {
        assert!(Snippet::new(Label::new("empty").unwrap(), "   ").is_err());
        let s = Snippet::new(Label::new("disk").unwrap(), "df -h").unwrap();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Snippet>(&json).unwrap(), s);
    }
}
