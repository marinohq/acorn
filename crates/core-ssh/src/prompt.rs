//! Interactive authentication prompts.
//!
//! Servers can ask for input in the middle of a login (a password, a one-time code),
//! so the caller supplies an [`AuthPrompter`] and the connection waits for its answer.
//! Prompt text comes from the server and is untrusted: it is stripped of control
//! characters and bounded before it reaches a UI. Answers are [`SecretString`]s.

use std::future::Future;
use std::pin::Pin;

use core_domain::{Hostname, Port, Username};
use secrecy::SecretString;

const MAX_TEXT_CHARS: usize = 1024;
pub(crate) const MAX_PROMPT_FIELDS: usize = 8;

/// Which SSH authentication method is asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthPromptKind {
    /// Plain password authentication.
    Password,
    /// A server-driven challenge (PAM password, one-time code, ...).
    KeyboardInteractive,
}

/// One value the user is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthPromptField {
    /// Label shown next to the input, e.g. `Verification code:`.
    pub label: String,
    /// Whether the typed value may be shown on screen.
    pub echo: bool,
}

/// A request for the user to type something during authentication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthPromptRequest {
    /// Host that is asking. For a jump hop this is the hop, not the final target.
    pub host: Hostname,
    /// Port of `host`.
    pub port: Port,
    /// Username being authenticated on `host`.
    pub username: Username,
    /// Index into the ProxyJump chain, or `None` for the final target.
    pub hop: Option<usize>,
    /// Method that is asking.
    pub kind: AuthPromptKind,
    /// Optional title sent by the server.
    pub title: String,
    /// Optional instructions sent by the server.
    pub instructions: String,
    /// Values to ask for, in order. Never empty.
    pub fields: Vec<AuthPromptField>,
    /// 1 for the first try, higher after a rejected answer.
    pub attempt: u32,
}

impl AuthPromptRequest {
    /// Whether the answer is a reusable password (as opposed to a one-time code).
    #[must_use]
    pub fn is_password(&self) -> bool {
        self.kind == AuthPromptKind::Password || is_password_challenge(&self.fields)
    }
}

/// Future returned by [`AuthPrompter::prompt`]. `None` means the user cancelled.
pub type PromptFuture<'a> = Pin<Box<dyn Future<Output = Option<Vec<SecretString>>> + Send + 'a>>;

/// Asks the user for authentication input.
pub trait AuthPrompter: Send + Sync {
    /// Return one answer per field, or `None` to abort the connection.
    fn prompt(&self, request: AuthPromptRequest) -> PromptFuture<'_>;
}

/// A single hidden field that asks for a password. One-time codes never match, even
/// when they are described as a "one-time password".
pub(crate) fn is_password_challenge(fields: &[AuthPromptField]) -> bool {
    let [field] = fields else { return false };
    let label = field.label.to_lowercase();
    let one_time = ["one-time", "one time", "otp", "code", "token", "new "];
    !field.echo && label.contains("password") && !one_time.iter().any(|w| label.contains(w))
}

/// Turns the direction of a text around, or draws nothing. Without U+200C, U+200D and U+FE0F,
/// which Persian and emoji need. The desktop app has the same list in `shownName.ts`.
#[must_use]
pub const fn is_misleading(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0e}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e007f}'
            | '\u{e0100}'..='\u{e01ef}'
    )
}

/// Make server-supplied text safe to show: no control or bidi-override characters,
/// bounded length.
#[must_use]
pub fn clean_text(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !(c.is_control() || is_misleading(*c)))
        .take(MAX_TEXT_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(label: &str, echo: bool) -> AuthPromptField {
        AuthPromptField {
            label: label.into(),
            echo,
        }
    }

    #[test]
    fn only_a_single_hidden_password_field_counts_as_a_password() {
        assert!(is_password_challenge(&[field("Password: ", false)]));
        assert!(is_password_challenge(&[field("(ada@db) Password:", false)]));
        for label in [
            "Verification code: ",
            "One-time password (OATH) for `ada':",
            "OTP password:",
            "New password:",
        ] {
            assert!(!is_password_challenge(&[field(label, false)]), "{label}");
        }
        assert!(!is_password_challenge(&[field("Password: ", true)]));
        assert!(!is_password_challenge(&[
            field("Password: ", false),
            field("Password: ", false)
        ]));
        assert!(!is_password_challenge(&[]));
    }

    #[test]
    fn server_text_cannot_carry_escape_sequences_or_grow_without_bound() {
        assert_eq!(
            clean_text("\x1b]52;c;ZXZpbA==\x07Code\u{202e}:\r\n"),
            "]52;c;ZXZpbA==Code:"
        );
        assert_eq!(clean_text(&"x".repeat(100_000)).len(), MAX_TEXT_CHARS);
    }
}
