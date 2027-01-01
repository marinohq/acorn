//! From a saved password to a key: make it, put it on the server, prove it over a second
//! connection, and only then let the host use it.
//!
//! The key is in the vault before it is on the server, so whatever breaks, no server holds a key
//! whose other half is lost. The password is never changed or deleted.

use core_domain::{
    Credential, CredentialSecret, ItemId, ItemKind, ItemMeta, ItemPayload, Label, Username,
};
use core_ssh::{
    AuthPrompter, ConnectError, ConnectTarget, ProofError, SshConfig, TrustSnapshot,
    connect_interactive, generate_ed25519, install_public_key, prove_key, public_key_line,
};
use secrecy::SecretString;
use serde::Serialize;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::watch;

use crate::{ActiveVault, AppState, EventSink, TerminalEventDto, auth_prompt, sync, way_to};

/// How it ended. No secrets, and nothing that only the server knows.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum ToKeyDto {
    /// The host signs in with the key from now on.
    Switched,
    /// The server has the key and doesn't accept it by itself. The host is as it was.
    #[serde(rename_all = "camelCase")]
    NotProven {
        writable_by_others: bool,
    },
    /// The key couldn't be put on the server.
    NotInstalled {
        message: String,
    },
    /// The key of the server is unknown or has changed: that is settled by connecting, not here.
    HostKey,
    Cancelled,
    Failed {
        message: String,
    },
}

impl ToKeyDto {
    fn failed(e: impl ToString) -> Self {
        Self::Failed {
            message: e.to_string(),
        }
    }

    fn not_connected(e: ConnectError) -> Self {
        match e {
            ConnectError::AuthCancelled => Self::Cancelled,
            ConnectError::HostKeyRejected(_) => Self::HostKey,
            e => Self::failed(e),
        }
    }
}

/// What was read from the vault at the start. The host may only be switched if all of it is still
/// so at the end.
struct Plan {
    host: ItemId,
    revision: u64,
    label: Label,
    password: ItemId,
    target: ConnectTarget,
    trust: TrustSnapshot,
    ssh: SshConfig,
}

impl Plan {
    fn of(active: &ActiveVault, id: ItemId) -> Result<Self, String> {
        let (host, target, trust, ssh) = way_to(active, id)?;
        let (meta, _) = active.index.host(id).ok_or("host not found")?;
        Ok(Self {
            host: id,
            revision: meta.revision,
            password: password_of(active, id).ok_or("this host has no saved password")?,
            label: host.label,
            target,
            trust,
            ssh,
        })
    }
}

/// The saved password that a host signs in with, also if its group has it.
fn password_of(active: &ActiveVault, host: ItemId) -> Option<ItemId> {
    let id = active.index.complete_host(host)?.credential?;
    let (_, cred) = active.index.credential(id)?;
    matches!(cred.secret, CredentialSecret::Password { .. }).then_some(id)
}

/// The key that takes the place of this password for this user: one made earlier, or a new one.
/// Servers that share a password share the key too. They only ever see its public half.
fn key_for(
    state: &AppState,
    plan: &Plan,
    locked: &watch::Receiver<u64>,
) -> Result<(ItemId, SecretString), String> {
    let mut guard = state.active.lock().map_err(|_| "state lock poisoned")?;
    let active = guard.as_mut().ok_or("vault is locked")?;
    if locked.has_changed().unwrap_or(true) {
        return Err("the vault was locked".into());
    }
    sync::reload_if_changed(state, active)?;
    let user = &plan.target.username;
    let made = active.index.credentials().find_map(|(m, c)| {
        let CredentialSecret::PrivateKey {
            private_key,
            passphrase: None,
            ..
        } = &c.secret
        else {
            return None;
        };
        (c.replaces == Some(plan.password) && c.username.as_ref() == Some(user))
            .then(|| (m.id, private_key.clone()))
    });
    if let Some(made) = made {
        return Ok(made);
    }
    let label = Label::new(format!("{} key", plan.label)).unwrap_or_else(|_| plan.label.clone());
    let key = generate_ed25519(label.as_str()).map_err(|e| e.to_string())?;
    let cred = new_credential(label, user.clone(), key.private_key.clone(), plan.password);
    let meta = ItemMeta::new(active.info.id, ItemKind::Credential);
    put(state, active, meta, ItemPayload::Credential(cred))?;
    active.credentials_changed();
    Ok((meta.id, key.private_key))
}

/// It carries the username of the first connection, because that of a credential comes before all
/// others. Otherwise the host could sign in as somebody else with the key than with the password.
fn new_credential(
    label: Label,
    username: Username,
    private_key: SecretString,
    password: ItemId,
) -> Credential {
    Credential {
        label,
        username: Some(username),
        secret: CredentialSecret::PrivateKey {
            private_key,
            passphrase: None,
            certificate: None,
        },
        replaces: Some(password),
        newer: core_domain::Newer::default(),
    }
}

fn put(
    state: &AppState,
    active: &mut ActiveVault,
    meta: ItemMeta,
    payload: ItemPayload,
) -> Result<(), String> {
    let store = state.open_store()?;
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    Ok(())
}

/// Let the host use the key. Only this host: its group and the password stay as they are.
fn switch(
    state: &AppState,
    plan: &Plan,
    key: ItemId,
    locked: &watch::Receiver<u64>,
) -> Result<(), String> {
    let mut guard = state.active.lock().map_err(|_| "state lock poisoned")?;
    let active = guard.as_mut().ok_or("vault is locked")?;
    if locked.has_changed().unwrap_or(true) {
        return Err("the vault was locked".into());
    }
    sync::reload_if_changed(state, active)?;
    let unchanged = password_of(active, plan.host) == Some(plan.password);
    let (meta, host) = active
        .index
        .host(plan.host)
        .filter(|(m, _)| unchanged && m.revision == plan.revision)
        .ok_or("This host was changed in the meantime. Try again.")?;
    let (meta, mut host) = (meta.bumped(), host.clone());
    host.credential = Some(key);
    put(state, active, meta, ItemPayload::Host(host))
}

/// Everything but the lock, which ends this from outside.
async fn run(
    state: &AppState,
    plan: Plan,
    locked: watch::Receiver<u64>,
    prompter: &dyn AuthPrompter,
    done: impl Fn(&'static str) + Send + Sync,
) -> ToKeyDto {
    let first = match connect_interactive(&plan.target, &plan.trust, &plan.ssh, prompter).await {
        Ok(s) => s,
        Err(e) => return ToKeyDto::not_connected(e),
    };
    let result = async {
        let Some(seen) = first.negotiated_info() else {
            return ToKeyDto::failed("the connection says nothing about its server");
        };
        let (key, private_key) = match key_for(state, &plan, &locked) {
            Ok(k) => k,
            Err(e) => return ToKeyDto::failed(e),
        };
        let public_key = match public_key_line(&private_key, None) {
            Ok(k) => k,
            Err(e) => return ToKeyDto::failed(e),
        };
        let installed = match install_public_key(&first, &public_key).await {
            Ok(i) => i,
            Err(e) => {
                return ToKeyDto::NotInstalled {
                    message: e.to_string(),
                };
            }
        };
        done("installed");
        let proof = prove_key(
            &plan.target,
            &private_key,
            &seen,
            &plan.trust,
            &plan.ssh,
            prompter,
        );
        match proof.await {
            Ok(()) => done("proven"),
            Err(ProofError::Refused) => {
                return ToKeyDto::NotProven {
                    writable_by_others: installed.writable_by_others,
                };
            }
            Err(ProofError::Cancelled) => return ToKeyDto::Cancelled,
            Err(ProofError::Connect(e)) => return ToKeyDto::not_connected(e),
            Err(e) => return ToKeyDto::failed(e),
        }
        match switch(state, &plan, key, &locked) {
            Ok(()) => ToKeyDto::Switched,
            Err(e) => ToKeyDto::failed(e),
        }
    }
    .await;
    first.close().await;
    result
}

#[tauri::command]
pub(crate) async fn hosts_to_key(
    state: State<'_, AppState>,
    host_id: String,
    on_event: Channel<InvokeResponseBody>,
) -> Result<ToKeyDto, String> {
    let id: ItemId = host_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let (plan, mut locked) = {
        let guard = state.active.lock().map_err(|_| "state lock poisoned")?;
        let active = guard.as_ref().ok_or("vault is locked")?;
        (Plan::of(active, id)?, state.locks.subscribe())
    };
    let sink = EventSink::new(on_event);
    let prompter =
        auth_prompt::ChannelPrompter::new(state.auth_prompts.clone(), sink.clone(), false);
    let still_open = locked.clone();
    let work = run(&state, plan, still_open, &prompter, |step| {
        sink.event(&TerminalEventDto::Step { step });
    });
    Ok(tokio::select! {
        biased;
        _ = locked.changed() => ToKeyDto::failed("the vault was locked"),
        result = work => result,
    })
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{Group, Host, Hostname};
    use secrecy::ExposeSecret as _;

    use super::*;
    use crate::import::tests::open_state;

    /// Gone again after the test, also when it fails.
    struct TempHome(std::path::PathBuf);

    impl std::ops::Deref for TempHome {
        type Target = std::path::Path;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_home() -> TempHome {
        let home = std::env::temp_dir().join(format!("acorn-key-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        TempHome(home)
    }

    /// A host that has its password from its group, and the username from that password.
    fn vault(state: &AppState) -> (ItemId, ItemId, ItemId) {
        let mut guard = state.active.lock().unwrap();
        let active = guard.as_mut().unwrap();
        let vault = active.info.id;
        let password = ItemMeta::new(vault, ItemKind::Credential);
        let cred = Credential {
            label: Label::new("shared").unwrap(),
            username: Some(Username::new("deploy").unwrap()),
            secret: CredentialSecret::Password {
                password: "hunter2".into(),
            },
            replaces: None,
            newer: core_domain::Newer::default(),
        };
        let group = ItemMeta::new(vault, ItemKind::Group);
        let mut g = Group::new(Label::new("shop").unwrap());
        g.credential = Some(password.id);
        let host = ItemMeta::new(vault, ItemKind::Host);
        let mut h = Host::new(
            Label::new("web").unwrap(),
            Hostname::new("web.example").unwrap(),
        );
        h.username = Some(Username::new("somebody").unwrap());
        h.group = Some(group.id);
        for (meta, payload) in [
            (password, ItemPayload::Credential(cred)),
            (group, ItemPayload::Group(g)),
            (host, ItemPayload::Host(h)),
        ] {
            put(state, active, meta, payload).unwrap();
        }
        (host.id, group.id, password.id)
    }

    fn plan(state: &AppState, host: ItemId) -> Plan {
        Plan::of(state.active.lock().unwrap().as_ref().unwrap(), host).unwrap()
    }

    fn credential_of(state: &AppState, host: ItemId) -> Option<ItemId> {
        let guard = state.active.lock().unwrap();
        guard
            .as_ref()
            .unwrap()
            .index
            .host(host)
            .unwrap()
            .1
            .credential
    }

    #[test]
    fn only_the_host_changes_and_it_stays_the_same_user() {
        let home = temp_home();
        let state = open_state(&home);
        let (host, group, password) = vault(&state);
        let locked = state.locks.subscribe();
        let plan = plan(&state, host);
        let user = plan.target.username.clone();
        let (key, secret) = key_for(&state, &plan, &locked).unwrap();
        // A run that was cut short goes on with the key it made.
        let (again, same) = key_for(&state, &plan, &locked).unwrap();
        assert_eq!(key, again);
        assert_eq!(secret.expose_secret(), same.expose_secret());
        assert_eq!(credential_of(&state, host), None, "nothing is proven yet");

        switch(&state, &plan, key, &locked).unwrap();
        assert_eq!(credential_of(&state, host), Some(key));
        let guard = state.active.lock().unwrap();
        let active = guard.as_ref().unwrap();
        assert_eq!(way_to(active, host).unwrap().1.username, user);
        assert_eq!(
            active.index.group(group).unwrap().1.credential,
            Some(password)
        );
        assert!(matches!(
            active.index.credential(password).unwrap().1.secret,
            CredentialSecret::Password { .. }
        ));
        assert!(Plan::of(active, host).is_err(), "it has a key now");
    }

    #[test]
    fn a_lock_or_a_change_in_between_leaves_the_host_alone() {
        let home = temp_home();
        let state = open_state(&home);
        let (host, _, _) = vault(&state);
        let locked = state.locks.subscribe();
        let before = plan(&state, host);
        let (key, _) = key_for(&state, &before, &locked).unwrap();
        {
            let mut guard = state.active.lock().unwrap();
            let active = guard.as_mut().unwrap();
            let (meta, h) = active.index.host(host).unwrap();
            let (meta, h) = (meta.bumped(), h.clone());
            put(&state, active, meta, ItemPayload::Host(h)).unwrap();
        }
        assert!(switch(&state, &before, key, &locked).is_err());
        assert_eq!(credential_of(&state, host), None);

        let now = plan(&state, host);
        state.locks.send_modify(|n| *n += 1);
        assert!(switch(&state, &now, key, &locked).is_err());
        assert!(key_for(&state, &now, &locked).is_err());
        assert_eq!(credential_of(&state, host), None);
    }
}
