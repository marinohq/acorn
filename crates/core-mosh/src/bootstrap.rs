//! SSH bootstrap for `mosh-server`: runs `mosh-server new` over [`core_ssh::Session`]
//! and parses `MOSH CONNECT <port> <base64-key>` into a zeroizing [`MoshBootstrap`].

use std::fmt;

use base64::Engine;
use core_ssh::Session;
use secrecy::SecretBox;

use crate::MoshError;

/// Options for invoking `mosh-server new` over SSH.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BootstrapOptions {
    /// Path or binary name of `mosh-server` on the remote host (default: `"mosh-server"`).
    pub server_binary: String,
    /// Optional UDP port or range (`"60000:61000"`).
    pub udp_port: Option<String>,
    /// Locale passed via `-l LANG=...` (default: `"en_US.UTF-8"`).
    pub locale: String,
}

impl Default for BootstrapOptions {
    fn default() -> Self {
        Self {
            server_binary: "mosh-server".to_owned(),
            udp_port: None,
            locale: "en_US.UTF-8".to_owned(),
        }
    }
}

impl BootstrapOptions {
    /// Build the remote shell command line for bootstrapping `mosh-server`.
    #[must_use]
    pub fn build_command(&self) -> String {
        let port = self.udp_port.as_deref();
        let port = port.map(|p| format!(" -p {p}")).unwrap_or_default();
        let start = |locale: &str| {
            format!(
                "{} new -s -c 256 -l LANG={locale}{port}",
                self.server_binary
            )
        };
        // mosh-server refuses to start without a UTF-8 locale, and small systems often
        // have only C.UTF-8.
        format!("{} || {}", start(&self.locale), start("C.UTF-8"))
    }
}

/// Parsed `MOSH CONNECT` bootstrap credentials. The 128-bit session key is held in
/// [`SecretBox`] and redacted in `Debug`.
pub struct MoshBootstrap {
    pub udp_port: u16,
    pub key: SecretBox<[u8; 16]>,
}

impl fmt::Debug for MoshBootstrap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoshBootstrap")
            .field("udp_port", &self.udp_port)
            .field("key", &"[REDACTED]")
            .finish()
    }
}

/// Parse `MOSH CONNECT <port> <22-char base64 key>` from `mosh-server` output.
///
/// # Errors
/// Returns [`MoshError::BootstrapParse`] if no valid `MOSH CONNECT` line is found or the
/// key does not decode to exactly 16 bytes.
pub fn parse_mosh_connect(output: &str) -> Result<MoshBootstrap, MoshError> {
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("MOSH CONNECT ") {
            let mut parts = rest.split_whitespace();
            let port_str = parts.next().ok_or(MoshError::BootstrapParse)?;
            let key_b64 = parts.next().ok_or(MoshError::BootstrapParse)?;
            let udp_port: u16 = port_str.parse().map_err(|_| MoshError::BootstrapParse)?;
            if udp_port == 0 {
                return Err(MoshError::BootstrapParse);
            }
            let decoded = base64::engine::general_purpose::STANDARD_NO_PAD
                .decode(key_b64.trim_end_matches('='))
                .map_err(|_| MoshError::BootstrapParse)?;
            let key_arr: [u8; 16] = decoded.try_into().map_err(|_| MoshError::BootstrapParse)?;
            return Ok(MoshBootstrap {
                udp_port,
                key: SecretBox::new(Box::new(key_arr)),
            });
        }
    }
    Err(MoshError::BootstrapParse)
}

/// Launch `mosh-server new` over an authenticated [`Session`] and parse the connect line.
///
/// # Errors
/// Returns [`MoshError::Ssh`] on exec failure or [`MoshError::BootstrapParse`] if the
/// server did not output a valid `MOSH CONNECT` line.
pub async fn bootstrap_over_ssh(
    session: &Session,
    opts: &BootstrapOptions,
) -> Result<MoshBootstrap, MoshError> {
    let cmd = opts.build_command();
    let out = session.exec(&cmd).await?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if let Ok(b) = parse_mosh_connect(&stdout) {
        return Ok(b);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    parse_mosh_connect(&stderr)
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;

    #[test]
    fn parses_mosh_connect_and_redacts_debug() {
        // 16 zero bytes in base64 without padding = "AAAAAAAAAAAAAAAAAAAAAA"
        let sample = "\nMOSH CONNECT 60001 AAAAAAAAAAAAAAAAAAAAAA\n\nmosh-server (mosh 1.4.0)\n";
        let b = parse_mosh_connect(sample).unwrap();
        assert_eq!(b.udp_port, 60001);
        assert_eq!(*b.key.expose_secret(), [0u8; 16]);
        let dbg = format!("{b:?}");
        assert!(dbg.contains("REDACTED"));
        assert!(!dbg.contains("AAAAAA"));
    }

    #[test]
    fn rejects_invalid_bootstrap_lines() {
        assert!(parse_mosh_connect("no connect line").is_err());
        assert!(parse_mosh_connect("MOSH CONNECT 0 AAAAAAAAAAAAAAAAAAAAAA").is_err());
        assert!(parse_mosh_connect("MOSH CONNECT 60001 short").is_err());
    }
}
