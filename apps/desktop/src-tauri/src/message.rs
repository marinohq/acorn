//! Hosts from a copied message. The page learns that there is a password, never which.

use std::sync::Mutex;

use core_domain::{
    Credential, CredentialSecret, FoundServer, Host, Hostname, ItemKind, ItemMeta, ItemPayload,
    Label, Port, Username, read_message,
};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::import::store_item;
use crate::{AppState, clipboard_now, sync};

/// The message that is looked at, until something is done with it or the vault locks.
#[derive(Default)]
pub(crate) struct Message(Mutex<Read>);

#[derive(Default)]
struct Read {
    /// What was copied, and the servers in it.
    last: Option<(SecretString, Vec<FoundServer>)>,
    /// Goes up when the dialog closes or the vault locks, so a slow clipboard leaves nothing here.
    closed: u64,
}

impl Message {
    pub(crate) fn clear(&self) {
        if let Ok(mut message) = self.0.lock() {
            message.last = None;
            message.closed += 1;
        }
    }

    fn closed(&self) -> u64 {
        self.0.lock().map(|m| m.closed).unwrap_or_default()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FoundServerDto {
    hostname: String,
    port: u16,
    username: Option<String>,
    has_password: bool,
    /// Label of a host that has this address already.
    known: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TakenServerDto {
    /// Which of the servers found.
    index: usize,
    label: String,
    username: Option<String>,
    keep_password: bool,
}

/// Look for servers in the copied text. `text` is for systems where only the page can read it.
/// `None`: this is one of them.
#[tauri::command]
pub(crate) async fn message_read(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    text: Option<String>,
) -> Result<Option<Vec<FoundServerDto>>, String> {
    let closed = state.message.closed();
    let text = match text {
        Some(text) => Some(text),
        None => clipboard_now(&app).await?,
    };
    text.map(|t| look(&state, SecretString::from(t), closed))
        .transpose()
}

fn look(state: &AppState, text: SecretString, closed: u64) -> Result<Vec<FoundServerDto>, String> {
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let index = &guard.as_ref().ok_or_else(sync::not_open)?.index;
    let found = read_message(text.expose_secret());
    let shown = found
        .iter()
        .map(|f| FoundServerDto {
            hostname: f.hostname.to_string(),
            port: f.port.get(),
            username: f.username.as_ref().map(ToString::to_string),
            has_password: f.password.is_some(),
            known: index
                .hosts()
                .find(|(_, h)| h.port == f.port && has_address(h, &f.hostname))
                .map(|(_, h)| h.label.to_string()),
        })
        .collect();
    let mut message = state
        .message
        .0
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    if message.closed == closed {
        message.last = Some((text, found));
    }
    Ok(shown)
}

fn has_address(host: &Host, address: &Hostname) -> bool {
    host.addresses()
        .any(|a| a.as_str().eq_ignore_ascii_case(address.as_str()))
}

/// Save the chosen servers, and their passwords as credentials. Never connects.
#[tauri::command]
pub(crate) async fn message_take(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    chosen: Vec<TakenServerDto>,
    clear_clipboard: bool,
) -> Result<usize, String> {
    let (text, saved) = take(&state, &chosen)?;
    if clear_clipboard {
        // Somebody may have copied something else since.
        let now = clipboard_now(&app).await.ok().flatten();
        if now.is_some_and(|n| n == text.expose_secret()) {
            // The hosts are saved, so this is no reason to say that it failed.
            if let Err(e) = crate::clear_clipboard(&app) {
                tracing::warn!(error = %e, "the clipboard stays as it is");
            }
        }
    }
    Ok(saved)
}

fn take(state: &AppState, chosen: &[TakenServerDto]) -> Result<(SecretString, usize), String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(sync::not_open)?;
    sync::reload_if_changed(state, active)?;
    let mut message = state
        .message
        .0
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let (_, found) = message
        .last
        .as_ref()
        .ok_or_else(|| "The message is gone. Copy it again.".to_owned())?;
    // Everything is checked before anything is saved.
    let mut items = Vec::new();
    for take in chosen {
        let server = found
            .get(take.index)
            .ok_or_else(|| "unknown server".to_owned())?;
        items.extend(items_of(server, take, active.info.id)?);
    }
    // All or none, so that another try makes no doubles.
    state
        .open_store()?
        .restore_items(&active.unlocked, &items)
        .map_err(|e| e.to_string())?;
    for (meta, payload) in items {
        active.index.insert(meta, payload);
    }
    active.credentials_changed();
    let text = message
        .last
        .take()
        .map(|(text, _)| text)
        .unwrap_or_default();
    Ok((text, chosen.len()))
}

fn items_of(
    server: &FoundServer,
    take: &TakenServerDto,
    vault: core_domain::VaultId,
) -> Result<Vec<(ItemMeta, ItemPayload)>, String> {
    let label = match take.label.trim() {
        "" => server.hostname.as_str(),
        typed => typed,
    };
    let label = Label::new(label).map_err(|e| e.to_string())?;
    let username = take
        .username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(Username::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    let mut host = Host::new(label.clone(), server.hostname.clone());
    host.port = if server.port == Port::default() {
        host.port
    } else {
        server.port
    };
    host.username.clone_from(&username);
    let mut items = Vec::new();
    if let Some(password) = server.password.as_ref().filter(|_| take.keep_password) {
        let meta = ItemMeta::new(vault, ItemKind::Credential);
        host.credential = Some(meta.id);
        let credential = Credential {
            label,
            username,
            secret: CredentialSecret::Password {
                password: password.clone(),
            },
            newer: core_domain::Newer::default(),
        };
        items.push((meta, ItemPayload::Credential(credential)));
    }
    host.validate().map_err(|e| e.to_string())?;
    items.push((
        ItemMeta::new(vault, ItemKind::Host),
        ItemPayload::Host(host),
    ));
    Ok(items)
}

/// Whether `text` is still the message, for systems where only the page can clear the clipboard.
#[tauri::command]
pub(crate) fn message_copied(state: State<'_, AppState>, text: String) -> bool {
    is_message(&state, &SecretString::from(text))
}

fn is_message(state: &AppState, text: &SecretString) -> bool {
    state.message.0.lock().is_ok_and(|m| {
        m.last
            .as_ref()
            .is_some_and(|(t, _)| t.expose_secret() == text.expose_secret())
    })
}

/// The dialog was closed.
#[tauri::command]
pub(crate) fn message_forget(state: State<'_, AppState>) {
    state.message.clear();
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::import::tests::open_state;

    const MESSAGE: &str = "IP: 192.0.2.10\nUser: root\nPassword: Xk9#mQ2v";

    #[test]
    fn a_message_read_after_the_dialog_closed_is_not_kept() {
        let home = std::env::temp_dir().join(format!("acorn-late-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        let state = open_state(&home);
        let text = || SecretString::from(MESSAGE);
        look(&state, text(), state.message.closed()).unwrap();
        assert!(is_message(&state, &text()));
        assert!(!is_message(&state, &SecretString::from("else")));
        let before = state.message.closed();
        state.message.clear();
        look(&state, text(), before).unwrap();
        assert!(!is_message(&state, &text()));
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_page_learns_of_the_password_but_not_which() {
        let home = std::env::temp_dir().join(format!("acorn-message-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        let state = open_state(&home);
        let shown = look(&state, SecretString::from(MESSAGE), state.message.closed()).unwrap();
        let json = serde_json::to_string(&shown).unwrap();
        assert!(json.contains("\"hasPassword\":true") && !json.contains("Xk9"));
        assert_eq!(shown[0].known, None);

        let choice = |label: &str| TakenServerDto {
            index: 0,
            label: label.to_owned(),
            username: Some("root".to_owned()),
            keep_password: true,
        };
        assert!(take(&state, &[choice("bad\nname")]).is_err());
        assert_eq!(take(&state, &[choice("web")]).unwrap().1, 1);
        {
            let guard = state.active.lock().unwrap();
            let index = &guard.as_ref().unwrap().index;
            assert_eq!((index.hosts().count(), index.credentials().count()), (1, 1));
            let (_, host) = index.hosts().next().unwrap();
            let (_, saved) = index.credential(host.credential.unwrap()).unwrap();
            assert!(matches!(
                &saved.secret,
                CredentialSecret::Password { password } if password.expose_secret() == "Xk9#mQ2v"
            ));
        }
        // Used once, and known the next time.
        assert!(take(&state, &[choice("web")]).is_err());
        let again = look(&state, SecretString::from(MESSAGE), state.message.closed()).unwrap();
        assert_eq!(again[0].known.as_deref(), Some("web"));
        state.message.clear();
        assert!(take(&state, &[choice("web")]).is_err());
        drop(state);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
