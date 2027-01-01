//! Creating SSH keys in the vault and installing them on servers.
//!
//! Only the public half ever reaches the webview.

use std::sync::Arc;

use core_domain::{Credential, CredentialSecret, ItemId, ItemKind, ItemMeta, ItemPayload, Label};
use core_ssh::{generate_ed25519, install_public_key, public_key_line};
use serde::Serialize;
use tauri::State;

use crate::{AppState, CredentialSummaryDto, cred_to_dto};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GeneratedKeyDto {
    credential: CredentialSummaryDto,
    public_key: String,
}

#[tauri::command(async)]
pub(crate) fn keys_generate(
    state: State<'_, AppState>,
    label: String,
) -> Result<GeneratedKeyDto, String> {
    let label = Label::new(label).map_err(|e| e.to_string())?;
    let key = generate_ed25519(label.as_str()).map_err(|e| e.to_string())?;
    let cred = Credential {
        label,
        username: None,
        secret: CredentialSecret::PrivateKey {
            private_key: key.private_key,
            passphrase: None,
            certificate: None,
        },
        replaces: None,
        newer: core_domain::Newer::default(),
    };
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let meta = ItemMeta::new(active.info.id, ItemKind::Credential);
    let payload = ItemPayload::Credential(cred.clone());
    state
        .open_store()?
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| e.to_string())?;
    active.index.insert(meta, payload);
    active.credentials_changed();
    Ok(GeneratedKeyDto {
        credential: cred_to_dto(&meta, &cred),
        public_key: key.public_key,
    })
}

fn public_key_of(state: &AppState, credential_id: &str) -> Result<String, String> {
    let id: ItemId = credential_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
    let (_, cred) = active
        .index
        .credential(id)
        .ok_or_else(|| "credential not found".to_owned())?;
    match &cred.secret {
        CredentialSecret::PrivateKey {
            private_key,
            passphrase,
            ..
        } => public_key_line(private_key, passphrase.as_ref()).map_err(|e| e.to_string()),
        _ => Err("this credential has no key".to_owned()),
    }
}

#[tauri::command(async)]
pub(crate) fn keys_public(
    state: State<'_, AppState>,
    credential_id: String,
) -> Result<String, String> {
    public_key_of(&state, &credential_id)
}

/// Returns `false` if the server already had the key.
#[tauri::command]
pub(crate) async fn keys_install(
    state: State<'_, AppState>,
    credential_id: String,
    session_id: String,
) -> Result<bool, String> {
    let public_key = public_key_of(&state, &credential_id)?;
    let session = state
        .sessions
        .lock()
        .await
        .get(&session_id)
        .map(|h| Arc::clone(&h.session))
        .ok_or_else(|| "session not found".to_owned())?;
    install_public_key(&session, &public_key)
        .await
        .map(|i| i.added)
        .map_err(|e| e.to_string())
}
