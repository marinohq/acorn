//! Whether a server takes a key, tried on a connection of its own.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use secrecy::SecretString;

use crate::{
    AuthMethod, AuthPromptRequest, AuthPrompter, ConnectError, ConnectTarget, NegotiatedInfo,
    PromptFuture, SshConfig, SshError, TrustSnapshot, connect_interactive_at,
};

/// Why a key isn't proven.
#[derive(Debug, thiserror::Error)]
pub enum ProofError {
    /// The server answered, and the key alone doesn't open it.
    #[error("the server doesn't accept the key by itself")]
    Refused,
    /// The same address led to another machine than before.
    #[error("another server answered at the same address")]
    AnotherServer,
    /// The user closed a question of a jump host.
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Connect(ConnectError),
    /// Signed in, but nothing can be run there.
    #[error(transparent)]
    Session(#[from] SshError),
}

/// Jump hosts may ask the user as always. The server itself gets no answer: a password typed now
/// would open it, and prove nothing about the key.
struct OnlyJumpHosts<'a> {
    user: &'a dyn AuthPrompter,
    target_asked: AtomicBool,
}

impl AuthPrompter for OnlyJumpHosts<'_> {
    fn prompt(&self, request: AuthPromptRequest) -> PromptFuture<'_> {
        if request.hop.is_some() {
            return self.user.prompt(request);
        }
        self.target_asked.store(true, Ordering::Relaxed);
        Box::pin(async { None })
    }
}

/// Sign in to `target` once more, over new connections and with nothing but this key, and run a
/// command. `first` is the connection that the key was installed over.
///
/// # Errors
/// [`ProofError`]. Nothing may rely on the key then.
pub async fn prove_key(
    target: &ConnectTarget,
    private_key: &SecretString,
    first: &NegotiatedInfo,
    trust: &TrustSnapshot,
    config: &SshConfig,
    prompter: &dyn AuthPrompter,
) -> Result<(), ProofError> {
    let mut target = target.clone();
    target.auth = vec![AuthMethod::private_key(private_key.clone(), None)];
    let prompter = OnlyJumpHosts {
        user: prompter,
        target_asked: AtomicBool::new(false),
    };
    let stop = AtomicUsize::new(0);
    let session = connect_interactive_at(&target, trust, config, &prompter, &stop)
        .await
        .map_err(|e| {
            let at_target = stop.load(Ordering::Relaxed) == target.jump_chain.len();
            match e {
                ConnectError::AuthCancelled if prompter.target_asked.load(Ordering::Relaxed) => {
                    ProofError::Refused
                }
                ConnectError::AuthCancelled => ProofError::Cancelled,
                ConnectError::AuthFailed { .. } if at_target => ProofError::Refused,
                e => ProofError::Connect(e),
            }
        })?;
    let same = session
        .negotiated_info()
        .is_some_and(|now| now.host_fingerprint == first.host_fingerprint);
    let ran = session.exec("true").await;
    session.close().await;
    if !same {
        return Err(ProofError::AnotherServer);
    }
    ran?;
    Ok(())
}
