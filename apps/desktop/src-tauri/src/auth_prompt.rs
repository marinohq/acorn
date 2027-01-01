//! Bridges `core-ssh` authentication prompts to the webview and back.
//!
//! The webview is the one place a user can type a password, so answers have to cross
//! IPC once, inbound. They become [`SecretString`]s immediately and are never sent back.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use core_domain::{Credential, CredentialSecret, ItemId, ItemKind, ItemMeta, ItemPayload, Label};
use core_ssh::{AuthPromptKind, AuthPromptRequest, AuthPrompter, PromptFuture};
use secrecy::SecretString;
use serde::Serialize;
use tauri::State;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::stream::EventSink;
use crate::{ActiveVault, AppState, TerminalEventDto};

/// Servers usually give up after two minutes (`LoginGraceTime`); don't outlive them by much.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(180);

pub(crate) struct PromptAnswer {
    answers: Vec<SecretString>,
    save: bool,
}

/// Prompts waiting for the user, by prompt id.
#[derive(Clone, Default)]
pub(crate) struct PendingPrompts(Arc<Mutex<HashMap<String, oneshot::Sender<PromptAnswer>>>>);

impl PendingPrompts {
    fn register(&self, id: &str) -> oneshot::Receiver<PromptAnswer> {
        let (tx, rx) = oneshot::channel();
        if let Ok(mut map) = self.0.lock() {
            map.insert(id.to_owned(), tx);
        }
        rx
    }

    fn take(&self, id: &str) -> Option<oneshot::Sender<PromptAnswer>> {
        self.0.lock().ok().and_then(|mut map| map.remove(id))
    }

    /// Cancel every open prompt (the vault was locked).
    pub(crate) fn cancel_all(&self) {
        if let Ok(mut map) = self.0.lock() {
            map.clear();
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthPromptFieldDto {
    label: String,
    echo: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AuthPromptDto {
    prompt_id: String,
    hostname: String,
    port: u16,
    username: String,
    is_jump_host: bool,
    kind: &'static str,
    title: String,
    instructions: String,
    fields: Vec<AuthPromptFieldDto>,
    attempt: u32,
    can_save: bool,
}

/// Sends prompts over the connection's event channel and waits for `ssh_auth_respond`.
pub(crate) struct ChannelPrompter {
    pending: PendingPrompts,
    sink: EventSink,
    /// Only a saved host has somewhere to keep a password.
    can_save: bool,
    to_save: Mutex<Option<SecretString>>,
}

impl ChannelPrompter {
    pub(crate) fn new(pending: PendingPrompts, sink: EventSink, can_save: bool) -> Self {
        Self {
            pending,
            sink,
            can_save,
            to_save: Mutex::new(None),
        }
    }

    /// The last password the user asked to keep. Read it only after a successful sign-in.
    pub(crate) fn password_to_save(self) -> Option<SecretString> {
        self.to_save.into_inner().ok().flatten()
    }

    async fn ask(&self, request: AuthPromptRequest) -> Option<Vec<SecretString>> {
        let prompt_id = Uuid::now_v7().to_string();
        let can_save = self.can_save && request.hop.is_none() && request.is_password();
        let answer = self.pending.register(&prompt_id);
        let sent = self.sink.event(&TerminalEventDto::AuthPrompt {
            prompt: AuthPromptDto {
                prompt_id: prompt_id.clone(),
                hostname: request.host.to_string(),
                port: request.port.get(),
                username: request.username.to_string(),
                is_jump_host: request.hop.is_some(),
                kind: match request.kind {
                    AuthPromptKind::Password => "password",
                    AuthPromptKind::KeyboardInteractive => "keyboard_interactive",
                },
                title: request.title,
                instructions: request.instructions,
                fields: request
                    .fields
                    .into_iter()
                    .map(|f| AuthPromptFieldDto {
                        label: f.label,
                        echo: f.echo,
                    })
                    .collect(),
                attempt: request.attempt,
                can_save,
            },
        });
        let reply = if sent {
            tokio::time::timeout(ANSWER_TIMEOUT, answer)
                .await
                .ok()
                .and_then(Result::ok)
        } else {
            None
        };
        drop(self.pending.take(&prompt_id));
        let reply = reply?;
        if can_save && let Ok(mut slot) = self.to_save.lock() {
            // A retry replaces the rejected password, or forgets it.
            *slot = reply.answers.first().filter(|_| reply.save).cloned();
        }
        Some(reply.answers)
    }
}

impl AuthPrompter for ChannelPrompter {
    fn prompt(&self, request: AuthPromptRequest) -> PromptFuture<'_> {
        Box::pin(self.ask(request))
    }
}

/// Answer a prompt. `answers: null` cancels the connection.
#[tauri::command]
pub(crate) fn ssh_auth_respond(
    state: State<'_, AppState>,
    prompt_id: String,
    answers: Option<Vec<String>>,
    save: bool,
) -> Result<(), String> {
    respond(&state.auth_prompts, &prompt_id, answers, save)
}

fn respond(
    pending: &PendingPrompts,
    prompt_id: &str,
    answers: Option<Vec<String>>,
    save: bool,
) -> Result<(), String> {
    let answers = answers.map(|a| a.into_iter().map(SecretString::from).collect());
    let Some(sender) = pending.take(prompt_id) else {
        return Err("this sign-in request has expired; connect again".to_owned());
    };
    // Dropping the sender is how a prompt is cancelled.
    if let Some(answers) = answers {
        let _ = sender.send(PromptAnswer { answers, save });
    }
    Ok(())
}

/// Store a password that just worked as a credential and link it to its host.
pub(crate) fn save_host_password(
    state: &AppState,
    host_id: ItemId,
    username: core_domain::Username,
    password: SecretString,
) -> Result<(), String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(state, active)?;
    let store = state.open_store()?;
    let (cred, host) = password_items(active, host_id, username, password)?;
    // Credential first: a host must never point at a credential that was not stored.
    for (meta, payload) in [cred, host] {
        store
            .put_item(&active.unlocked, &meta, &payload)
            .map_err(|e| e.to_string())?;
        active.index.insert(meta, payload);
    }
    Ok(())
}

type Item = (ItemMeta, ItemPayload);

fn password_items(
    active: &ActiveVault,
    host_id: ItemId,
    username: core_domain::Username,
    password: SecretString,
) -> Result<(Item, Item), String> {
    let (host_meta, host) = active
        .index
        .host(host_id)
        .ok_or_else(|| "host not found".to_owned())?;
    let label = Label::new(format!("{username}@{}", host.label))
        .or_else(|_| Label::new("Saved password"))
        .map_err(|e| e.to_string())?;
    let meta = ItemMeta::new(active.info.id, ItemKind::Credential);
    let mut host = host.clone();
    host.credential = Some(meta.id);
    Ok((
        (
            meta,
            ItemPayload::Credential(Credential {
                label,
                username: Some(username),
                secret: CredentialSecret::Password { password },
                replaces: None,
                newer: core_domain::Newer::default(),
            }),
        ),
        (host_meta.bumped(), ItemPayload::Host(host)),
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use core_domain::{Host, Hostname, Port, Timestamp, Username, VaultId, VaultInfo};
    use core_ssh::AuthPromptField;
    use core_store::VaultIndex;
    use core_vault::{AutoLock, KdfParams, create_vault};
    use secrecy::ExposeSecret;
    use tauri::ipc::InvokeResponseBody;

    use tauri::ipc::Channel;

    use super::*;

    fn request(label: &str, hop: Option<usize>, attempt: u32) -> AuthPromptRequest {
        AuthPromptRequest {
            host: Hostname::new("db.example").unwrap(),
            port: Port::SSH,
            username: Username::new("ada").unwrap(),
            hop,
            kind: AuthPromptKind::KeyboardInteractive,
            title: String::new(),
            instructions: String::new(),
            fields: vec![AuthPromptField {
                label: label.into(),
                echo: false,
            }],
            attempt,
        }
    }

    /// A prompter whose "UI" answers every prompt with `answer` and records the event JSON.
    fn prompter(
        answer: Option<&'static str>,
        save: bool,
    ) -> (ChannelPrompter, Arc<Mutex<Vec<serde_json::Value>>>) {
        let pending = PendingPrompts::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (ui_pending, ui_seen) = (pending.clone(), Arc::clone(&seen));
        let channel = Channel::new(move |body| {
            let InvokeResponseBody::Json(text) = body else {
                panic!("expected JSON")
            };
            let event: serde_json::Value = serde_json::from_str(&text).unwrap();
            let id = event["prompt"]["promptId"].as_str().unwrap().to_owned();
            ui_seen.lock().unwrap().push(event);
            respond(&ui_pending, &id, answer.map(|a| vec![a.to_owned()]), save).unwrap();
            Ok(())
        });
        (
            ChannelPrompter::new(pending, EventSink::new(channel), true),
            seen,
        )
    }

    #[tokio::test]
    async fn an_answer_reaches_the_connection_and_the_prompt_is_forgotten() {
        let (p, seen) = prompter(Some("hunter2-secret"), true);
        let answers = p.ask(request("Password:", None, 1)).await.unwrap();
        assert_eq!(answers[0].expose_secret(), "hunter2-secret");
        assert!(p.pending.0.lock().unwrap().is_empty());

        let events = seen.lock().unwrap();
        assert_eq!(events[0]["type"], "auth_prompt");
        assert_eq!(events[0]["prompt"]["hostname"], "db.example");
        assert_eq!(events[0]["prompt"]["canSave"], true);
        assert!(!events[0].to_string().contains("hunter2"));
        assert_eq!(
            p.password_to_save().unwrap().expose_secret(),
            "hunter2-secret"
        );
    }

    #[tokio::test]
    async fn cancelling_returns_nothing() {
        let (p, _) = prompter(None, true);
        assert!(p.ask(request("Password:", None, 1)).await.is_none());
        assert!(p.password_to_save().is_none());
    }

    #[tokio::test]
    async fn one_time_codes_and_jump_host_passwords_are_never_saved() {
        let (p, seen) = prompter(Some("123456"), true);
        p.ask(request("Verification code:", None, 1)).await.unwrap();
        p.ask(request("Password:", Some(0), 1)).await.unwrap();
        for e in seen.lock().unwrap().iter() {
            assert_eq!(e["prompt"]["canSave"], false);
        }
        assert!(p.password_to_save().is_none());
    }

    #[test]
    fn answering_an_expired_prompt_is_an_error() {
        let pending = PendingPrompts::default();
        assert!(respond(&pending, "gone", Some(vec!["x".into()]), false).is_err());
    }

    #[test]
    fn a_saved_password_becomes_a_credential_linked_to_the_host() {
        let vault = VaultId::new();
        let (_, unlocked, _) = create_vault(
            vault,
            &SecretString::from("test-master-password"),
            KdfParams::owasp_floor(),
        )
        .unwrap();
        let mut index = VaultIndex::default();
        let host_meta = ItemMeta::new(vault, ItemKind::Host);
        let host = Host::new(
            Label::new("db").unwrap(),
            Hostname::new("db.example").unwrap(),
        );
        index.insert(host_meta, ItemPayload::Host(host));
        let active = ActiveVault::new(
            VaultInfo {
                id: vault,
                name: Label::new("v").unwrap(),
                created_at: Timestamp::now(),
            },
            unlocked,
            index,
            AutoLock::new(Duration::from_secs(60), std::time::Instant::now()),
        );
        let ((cred_meta, cred), (new_meta, host)) = password_items(
            &active,
            host_meta.id,
            Username::new("ada").unwrap(),
            SecretString::from("pw"),
        )
        .unwrap();
        assert_eq!(new_meta.id, host_meta.id);
        let ItemPayload::Host(host) = host else {
            panic!("host expected")
        };
        assert_eq!(host.credential, Some(cred_meta.id));
        let ItemPayload::Credential(cred) = cred else {
            panic!("credential expected")
        };
        assert_eq!(cred.label.as_str(), "ada@db");
        assert_eq!(cred.secret.method(), "password");
    }
}
