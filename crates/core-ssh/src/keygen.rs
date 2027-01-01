//! Generating SSH keys and installing their public half on a server.

use russh::keys::ssh_key::LineEnding;
use russh::keys::{Algorithm, PrivateKey};
use secrecy::{ExposeSecret, SecretString};

use crate::{Session, SshError};

/// A new key pair. The private half never leaves [`SecretString`].
#[derive(Debug)]
pub struct GeneratedKey {
    /// OpenSSH private key (PEM), without a passphrase: the vault encrypts it.
    pub private_key: SecretString,
    /// One `authorized_keys` line.
    pub public_key: String,
}

/// Why a key could not be generated or installed.
#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("could not create the key")]
    Generate,
    #[error("the private key could not be read")]
    Unreadable,
    #[error(transparent)]
    Ssh(#[from] SshError),
    #[error("the server refused to save the key: {0}")]
    Refused(String),
}

/// Generate an Ed25519 key.
///
/// # Errors
/// [`KeyError::Generate`] if the key could not be encoded.
pub fn generate_ed25519(comment: &str) -> Result<GeneratedKey, KeyError> {
    let mut key =
        PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).map_err(|_| KeyError::Generate)?;
    let comment: String = comment.chars().filter(|c| !c.is_control()).collect();
    key.set_comment(comment);
    let pem = key
        .to_openssh(LineEnding::LF)
        .map_err(|_| KeyError::Generate)?;
    Ok(GeneratedKey {
        private_key: SecretString::from(pem.as_str()),
        public_key: key
            .public_key()
            .to_openssh()
            .map_err(|_| KeyError::Generate)?,
    })
}

/// The `authorized_keys` line for a stored private key.
///
/// # Errors
/// [`KeyError::Unreadable`] if the key or its passphrase is wrong.
pub fn public_key_line(
    private_key: &SecretString,
    passphrase: Option<&SecretString>,
) -> Result<String, KeyError> {
    russh::keys::decode_secret_key(
        private_key.expose_secret(),
        passphrase.map(ExposeSecret::expose_secret),
    )
    .ok()
    .and_then(|k| k.public_key().to_openssh().ok())
    .ok_or(KeyError::Unreadable)
}

/// What [`install_public_key`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Installed {
    /// `false` if the key was there already.
    pub added: bool,
    /// Others may write to the home folder, `~/.ssh` or the file. OpenSSH then ignores the keys.
    pub writable_by_others: bool,
}

/// Add a public key to `~/.ssh/authorized_keys` on the server, like `ssh-copy-id`.
///
/// # Errors
/// [`KeyError`] if the command could not run or the server refused the write.
pub async fn install_public_key(
    session: &Session,
    public_key: &str,
) -> Result<Installed, KeyError> {
    let out = session.exec(&install_script(public_key)).await?;
    if out.exit_status == Some(0) {
        let said = String::from_utf8_lossy(&out.stdout);
        let word = |w: &str| said.split_whitespace().any(|s| s == w);
        return Ok(Installed {
            added: !word("present"),
            writable_by_others: word("open"),
        });
    }
    let why: String = String::from_utf8_lossy(&out.stderr)
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    Err(KeyError::Refused(why))
}

fn install_script(public_key: &str) -> String {
    let key = shell_quote(public_key.trim());
    // A file without a final newline would otherwise glue the new key to the last one. Without the
    // right label, SELinux keeps the server from reading the file.
    let script = format!(
        "umask 077; d=~/.ssh; f=$d/authorized_keys; mkdir -p \"$d\" && touch \"$f\" || exit 1; \
         if grep -qxF -- {key} \"$f\"; then echo present; else \
         if [ -s \"$f\" ] && [ -n \"$(tail -c 1 \"$f\")\" ]; then echo >> \"$f\" || exit 1; fi; \
         printf \"%s\\n\" {key} >> \"$f\" || exit 1; \
         if command -v restorecon >/dev/null 2>&1; then restorecon -F \"$d\" \"$f\" >/dev/null 2>&1; fi; fi; \
         if ls -ldL ~ \"$d\" \"$f\" | cut -c6,9 | grep -q w; then echo open; fi; exit 0"
    );
    // The login shell may be fish or csh, which read none of this. They all know quotes and `exec`.
    format!("exec sh -c {}", shell_quote(&script))
}

/// Quote `s` as one literal word for a POSIX shell.
#[must_use]
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generated_key_can_be_used_and_its_public_half_recovered() {
        let key = generate_ed25519("ada@laptop\nssh-rsa evil").unwrap();
        assert!(key.public_key.starts_with("ssh-ed25519 "));
        assert_eq!(key.public_key.lines().count(), 1);
        assert_eq!(
            public_key_line(&key.private_key, None).unwrap(),
            key.public_key
        );
        assert!(!format!("{key:?}").contains("PRIVATE KEY"));
        let other = generate_ed25519("x").unwrap();
        assert_ne!(other.public_key, key.public_key);
    }

    #[test]
    fn quoting_leaves_nothing_for_the_shell_to_run() {
        assert_eq!(shell_quote("a'; rm -rf ~; '"), r"'a'\''; rm -rf ~; '\'''");
    }
}
