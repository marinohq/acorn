//! M2–M5 Tauri IPC commands: Snippets, Tunnels, SFTP, Themes & WCAG Guard,
//! opening servers in the user's own terminal, OpenSSH export, the built-in SSH agent,
//! vault health and `age` backup.
//!
//! Security boundary: ZERO secrets are ever returned to the webview.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use core_domain::{
    HealthFinding, Hostname, ItemId, ItemKind, ItemMeta, ItemPayload, Label, Port, Snippet, Tag,
    Tunnel, TunnelKind,
};
use core_sftp::{EntryKind, RemoteEntry, SftpClient, TransferJob};
#[cfg(unix)]
use core_ssh::{AgentKeyRing, SshAgentServer};
use core_ssh::{start_dynamic_socks5, start_local_forward, start_remote_forward};
use core_sshconfig::export_ssh_config;
use core_term::{DetectedTerminal, LaunchSpec, Terminal, detect_terminals, launch};
use core_theme::{
    ContrastAudit, TerminalTheme, ThemePreset, audit_theme_contrast, builtin_presets,
    ensure_aa_contrast, import_auto,
};
use core_vault::backup::{MAX_BACKUP_BYTES, export_encrypted, import_encrypted};
use core_vault::unlock_with_password;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::guard::write_backup;
use crate::{AppState, ManagedTunnel};

// ---------------------------------------------------------------------------
// Snippets
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetSummaryDto {
    pub id: String,
    /// Goes back with the form, so that it can't overwrite a change made since.
    pub revision: u64,
    pub label: String,
    pub command: String,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub auto_execute: bool,
    pub placeholders: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetInputDto {
    pub id: Option<String>,
    /// Of the one that was opened. Not needed for a new one.
    #[serde(default)]
    pub revision: Option<u64>,
    pub label: String,
    pub command: String,
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub auto_execute: bool,
}

fn snippet_to_dto(meta: &ItemMeta, s: &Snippet) -> SnippetSummaryDto {
    SnippetSummaryDto {
        id: meta.id.to_string(),
        revision: meta.revision,
        label: s.label.to_string(),
        command: s.command.clone(),
        description: s.description.clone(),
        tags: s.tags.iter().map(ToString::to_string).collect(),
        auto_execute: s.auto_execute,
        placeholders: s.placeholders(),
    }
}

#[tauri::command]
pub fn snippets_list(state: State<'_, AppState>) -> Result<Vec<SnippetSummaryDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(&state, active)?;
    Ok(active
        .index
        .snippets()
        .map(|(m, s)| snippet_to_dto(m, s))
        .collect())
}

#[tauri::command]
pub fn snippets_save(
    state: State<'_, AppState>,
    input: SnippetInputDto,
) -> Result<SnippetSummaryDto, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(&state, active)?;
    let mut snippet = Snippet::new(
        Label::new(input.label).map_err(|e| e.to_string())?,
        input.command,
    )
    .map_err(|e| e.to_string())?;
    snippet.description = input.description;
    snippet.auto_execute = input.auto_execute;
    for t in input.tags {
        snippet.tags.insert(Tag::new(t).map_err(|e| e.to_string())?);
    }

    let meta = if let Some(id_str) = input.id {
        let id: ItemId = id_str
            .parse()
            .map_err(|e: core_domain::ValidationError| e.to_string())?;
        let old = active.index.snippet(id);
        if let Some((_, old)) = old {
            snippet.newer = old.newer.clone();
        }
        crate::sync::after(old.map(|(m, _)| m), input.revision)?
    } else {
        ItemMeta::new(active.info.id, ItemKind::Snippet)
    };

    let dto = snippet_to_dto(&meta, &snippet);
    let payload = ItemPayload::Snippet(snippet);
    let store = state.open_store()?;
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| crate::sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    Ok(dto)
}

#[tauri::command]
pub fn snippets_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let item_id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let meta = active
        .index
        .snippet(item_id)
        .map(|(m, _)| *m)
        .ok_or_else(|| "snippet not found".to_owned())?;
    let store = state.open_store()?;
    store
        .delete_item(active.info.id, &meta)
        .map_err(|e| crate::sync::explain(&store, active, &e))?;
    active.index.remove(item_id);
    Ok(())
}

#[tauri::command]
pub fn snippets_render(
    state: State<'_, AppState>,
    id: String,
    values: BTreeMap<String, String>,
) -> Result<String, String> {
    let item_id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
    let (_, snippet) = active
        .index
        .snippet(item_id)
        .ok_or_else(|| "snippet not found".to_owned())?;
    snippet.render(&values).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Port-Forwarding Tunnels (-L, -R, -D)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelSummaryDto {
    pub id: String,
    /// Goes back with the form, so that it can't overwrite a change made since.
    pub revision: u64,
    pub label: String,
    pub host_id: String,
    pub summary: String,
    pub auto_start: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelInputDto {
    pub id: Option<String>,
    /// Of the one that was opened. Not needed for a new one.
    #[serde(default)]
    pub revision: Option<u64>,
    pub label: String,
    pub host_id: String,
    pub mode: String, // "local" | "remote" | "dynamic"
    pub bind_host: String,
    pub bind_port: u16,
    pub target_host: Option<String>,
    pub target_port: Option<u16>,
    #[serde(default)]
    pub auto_start: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveTunnelDto {
    pub tunnel_id: String,
    pub session_id: String,
    pub bound_addr: Option<String>,
    pub remote_bound_port: Option<u32>,
    pub active_connections: usize,
    pub total_connections: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
}

fn tunnel_to_dto(meta: &ItemMeta, t: &Tunnel) -> TunnelSummaryDto {
    TunnelSummaryDto {
        id: meta.id.to_string(),
        revision: meta.revision,
        label: t.label.to_string(),
        host_id: t.host_id.to_string(),
        summary: t.kind.summary(),
        auto_start: t.auto_start,
    }
}

#[tauri::command]
pub fn tunnels_list(state: State<'_, AppState>) -> Result<Vec<TunnelSummaryDto>, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(&state, active)?;
    Ok(active
        .index
        .tunnels()
        .map(|(m, t)| tunnel_to_dto(m, t))
        .collect())
}

#[tauri::command]
pub fn tunnels_save(
    state: State<'_, AppState>,
    input: TunnelInputDto,
) -> Result<TunnelSummaryDto, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(&state, active)?;
    let host_id: ItemId = input
        .host_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let bind_host = Hostname::new(input.bind_host).map_err(|e| e.to_string())?;
    let bind_port = Port::new(input.bind_port).map_err(|e| e.to_string())?;
    let kind = match input.mode.as_str() {
        "local" => TunnelKind::Local {
            bind_host,
            bind_port,
            target_host: Hostname::new(
                input
                    .target_host
                    .ok_or_else(|| "targetHost required for local forward".to_owned())?,
            )
            .map_err(|e| e.to_string())?,
            target_port: Port::new(
                input
                    .target_port
                    .ok_or_else(|| "targetPort required for local forward".to_owned())?,
            )
            .map_err(|e| e.to_string())?,
        },
        "remote" => TunnelKind::Remote {
            bind_host,
            bind_port,
            target_host: Hostname::new(
                input
                    .target_host
                    .ok_or_else(|| "targetHost required for remote forward".to_owned())?,
            )
            .map_err(|e| e.to_string())?,
            target_port: Port::new(
                input
                    .target_port
                    .ok_or_else(|| "targetPort required for remote forward".to_owned())?,
            )
            .map_err(|e| e.to_string())?,
        },
        "dynamic" => TunnelKind::Dynamic {
            bind_host,
            bind_port,
        },
        other => return Err(format!("unsupported tunnel mode: {other}")),
    };
    let mut tunnel = Tunnel::new(
        Label::new(input.label).map_err(|e| e.to_string())?,
        host_id,
        kind,
    );
    tunnel.auto_start = input.auto_start;

    let meta = if let Some(id_str) = input.id {
        let id: ItemId = id_str
            .parse()
            .map_err(|e: core_domain::ValidationError| e.to_string())?;
        let old = active.index.tunnel(id);
        if let Some((_, old)) = old {
            tunnel.newer = old.newer.clone();
        }
        crate::sync::after(old.map(|(m, _)| m), input.revision)?
    } else {
        ItemMeta::new(active.info.id, ItemKind::Tunnel)
    };

    let dto = tunnel_to_dto(&meta, &tunnel);
    let payload = ItemPayload::Tunnel(tunnel);
    let store = state.open_store()?;
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| crate::sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    Ok(dto)
}

#[tauri::command]
pub fn tunnels_delete(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let item_id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let meta = active
        .index
        .tunnel(item_id)
        .map(|(m, _)| *m)
        .ok_or_else(|| "tunnel not found".to_owned())?;
    let store = state.open_store()?;
    store
        .delete_item(active.info.id, &meta)
        .map_err(|e| crate::sync::explain(&store, active, &e))?;
    active.index.remove(item_id);
    Ok(())
}

const RUNS_ALREADY: &str = "this tunnel is already running";

#[tauri::command]
pub async fn tunnel_start(
    state: State<'_, AppState>,
    tunnel_id: String,
    session_id: String,
) -> Result<ActiveTunnelDto, String> {
    let tid: ItemId = tunnel_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let (tunnel, locked) = {
        let guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
        active
            .index
            .tunnel(tid)
            .map(|(_, t)| (t.clone(), state.locks.subscribe()))
            .ok_or_else(|| "tunnel not found".to_owned())?
    };
    let session = {
        let sessions = state.sessions.lock().await;
        sessions
            .get(&session_id)
            .map(|h| Arc::clone(&h.session))
            .ok_or_else(|| "active SSH session not found; connect to the host first".to_owned())?
    };
    // Started twice, the first one would end and take the port of the second with it. One whose
    // session is gone makes room.
    let running = state.active_tunnels.lock().await;
    let on = running.get(&tunnel_id).map(|m| m.session_id.clone());
    drop(running);
    if let Some(on) = on {
        if state.sessions.lock().await.contains_key(&on) {
            return Err(RUNS_ALREADY.to_owned());
        }
        let mut running = state.active_tunnels.lock().await;
        // Another start may have been quicker, and its tunnel lives.
        if running.get(&tunnel_id).is_some_and(|m| m.session_id != on) {
            return Err(RUNS_ALREADY.to_owned());
        }
        if let Some(old) = running.remove(&tunnel_id) {
            old.tunnel.stop();
        }
    }

    let active_tunnel = match tunnel.kind {
        TunnelKind::Local {
            bind_host,
            bind_port,
            target_host,
            target_port,
        } => {
            let bind = format!("{}:{}", bind_host.as_str(), bind_port.get());
            start_local_forward(
                session,
                &bind,
                target_host.as_str().to_owned(),
                target_port.get(),
            )
            .await
            .map_err(|e| e.to_string())?
        }
        TunnelKind::Dynamic {
            bind_host,
            bind_port,
        } => {
            let bind = format!("{}:{}", bind_host.as_str(), bind_port.get());
            start_dynamic_socks5(session, &bind)
                .await
                .map_err(|e| e.to_string())?
        }
        TunnelKind::Remote {
            bind_host,
            bind_port,
            target_host,
            target_port,
        } => start_remote_forward(
            session,
            bind_host.as_str(),
            bind_port.get(),
            target_host.as_str().to_owned(),
            target_port.get(),
        )
        .await
        .map_err(|e| e.to_string())?,
    };

    let stats = active_tunnel.stats();
    let dto = ActiveTunnelDto {
        tunnel_id: tunnel_id.clone(),
        session_id: session_id.clone(),
        bound_addr: active_tunnel.bound_addr().map(|a| a.to_string()),
        remote_bound_port: active_tunnel.remote_bound_port(),
        active_connections: stats.active_connections,
        total_connections: stats.total_connections,
        bytes_tx: stats.bytes_tx,
        bytes_rx: stats.bytes_rx,
    };
    let mut tunnels = state.active_tunnels.lock().await;
    // Locked meanwhile: dropping the tunnel stops it.
    if locked.has_changed().unwrap_or(true) {
        return Err("the vault was locked".to_owned());
    }
    // Dropping the new one would also cancel the first, if the server named the same port.
    if tunnels.contains_key(&tunnel_id) {
        return Err(RUNS_ALREADY.to_owned());
    }
    tunnels.insert(
        tunnel_id,
        ManagedTunnel {
            session_id,
            tunnel: active_tunnel,
        },
    );
    Ok(dto)
}

#[tauri::command]
pub async fn tunnel_stop(state: State<'_, AppState>, tunnel_id: String) -> Result<(), String> {
    if let Some(managed) = state.active_tunnels.lock().await.remove(&tunnel_id) {
        managed.tunnel.stop();
    }
    Ok(())
}

#[tauri::command]
pub async fn tunnels_active(state: State<'_, AppState>) -> Result<Vec<ActiveTunnelDto>, String> {
    let live_sessions: std::collections::HashSet<String> = {
        let sessions = state.sessions.lock().await;
        sessions.keys().cloned().collect()
    };
    let mut guard = state.active_tunnels.lock().await;
    let dead_ids: Vec<String> = guard
        .iter()
        .filter(|(_, m)| !live_sessions.contains(&m.session_id))
        .map(|(id, _)| id.clone())
        .collect();
    for id in dead_ids {
        if let Some(managed) = guard.remove(&id) {
            managed.tunnel.stop();
        }
    }
    Ok(guard
        .iter()
        .map(|(id, m)| {
            let s = m.tunnel.stats();
            ActiveTunnelDto {
                tunnel_id: id.clone(),
                session_id: m.session_id.clone(),
                bound_addr: m.tunnel.bound_addr().map(|a| a.to_string()),
                remote_bound_port: m.tunnel.remote_bound_port(),
                active_connections: s.active_connections,
                total_connections: s.total_connections,
                bytes_tx: s.bytes_tx,
                bytes_rx: s.bytes_rx,
            }
        })
        .collect())
}

// ---------------------------------------------------------------------------
// SFTP Browser & Transfer Queue
// ---------------------------------------------------------------------------

pub(crate) async fn open_sftp_for_session(
    state: &State<'_, AppState>,
    session_id: &str,
) -> Result<SftpClient, String> {
    let session = {
        let sessions = state.sessions.lock().await;
        sessions
            .get(session_id)
            .map(|h| Arc::clone(&h.session))
            .ok_or_else(|| "active SSH session not found".to_owned())?
    };
    SftpClient::open(&session).await.map_err(|e| e.to_string())
}

/// The session's SFTP channel for browsing, opened once and reused: a new one costs several
/// round trips per click. Copies use their own, so a big one doesn't slow the listing down.
async fn browse(state: &State<'_, AppState>, session_id: &str) -> Result<Arc<SftpClient>, String> {
    let slot = {
        let sessions = state.sessions.lock().await;
        sessions
            .get(session_id)
            .map(|h| Arc::clone(&h.sftp))
            .ok_or_else(|| "active SSH session not found".to_owned())?
    };
    let mut slot = slot.lock().await;
    if let Some(sftp) = slot.as_ref() {
        // The server may have ended it since.
        if sftp.canonicalize(".").await.is_ok() {
            return Ok(Arc::clone(sftp));
        }
    }
    *slot = None;
    let sftp = Arc::new(open_sftp_for_session(state, session_id).await?);
    *slot = Some(Arc::clone(&sftp));
    Ok(sftp)
}

/// Wire DTO for SFTP directory entries sent to the frontend.
/// Includes both `kind` (from `core-sftp`) and `is_dir` so frontend views never drift.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RemoteEntryDto {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub is_dir: bool,
    pub size: u64,
    pub permissions: u32,
    pub modified_at: Option<u32>,
}

impl From<RemoteEntry> for RemoteEntryDto {
    fn from(entry: RemoteEntry) -> Self {
        Self {
            is_dir: entry.kind == EntryKind::Directory,
            name: entry.name,
            path: entry.path,
            kind: entry.kind,
            size: entry.size,
            permissions: entry.permissions,
            modified_at: entry.modified_at,
        }
    }
}

#[tauri::command]
pub async fn sftp_list_dir(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> Result<(String, Vec<RemoteEntryDto>), String> {
    let sftp = browse(&state, &session_id).await?;
    let target = if path.trim().is_empty() {
        "."
    } else {
        path.trim()
    };
    let canonical = sftp.canonicalize(target).await.map_err(|e| e.to_string())?;
    let entries = sftp
        .list_dir(&canonical)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(RemoteEntryDto::from)
        .collect();
    Ok((canonical, entries))
}

#[tauri::command]
pub async fn sftp_mkdir(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> Result<(), String> {
    let sftp = browse(&state, &session_id).await?;
    sftp.mkdir(&path).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sftp_rename(
    state: State<'_, AppState>,
    session_id: String,
    from: String,
    to: String,
) -> Result<(), String> {
    let sftp = browse(&state, &session_id).await?;
    sftp.rename(&from, &to).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sftp_delete(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
    is_dir: bool,
) -> Result<(), String> {
    let sftp = browse(&state, &session_id).await?;
    if is_dir {
        sftp.remove_dir(&path).await
    } else {
        sftp.remove_file(&path).await
    }
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sftp_transfers(state: State<'_, AppState>) -> Result<Vec<TransferJob>, String> {
    Ok(state.transfer_queue.lock().await.list())
}

// ---------------------------------------------------------------------------
// Theme Studio & WCAG 2.2 AA Contrast Guard
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn themes_list() -> Vec<ThemePreset> {
    builtin_presets()
}

#[tauri::command]
pub fn themes_import(
    name: String,
    content: String,
) -> Result<(TerminalTheme, ContrastAudit), String> {
    let (_fmt, theme) = import_auto(&name, &content).map_err(|e| e.to_string())?;
    let audit = audit_theme_contrast(&theme);
    Ok((theme, audit))
}

#[tauri::command]
pub fn themes_auto_fix_contrast(theme: TerminalTheme) -> (TerminalTheme, ContrastAudit) {
    let fixed = ensure_aa_contrast(&theme);
    let audit = audit_theme_contrast(&fixed);
    (fixed, audit)
}

// ---------------------------------------------------------------------------
// The user's own terminal
// ---------------------------------------------------------------------------

#[tauri::command(async)]
pub fn terminals_detect() -> Vec<DetectedTerminal> {
    detect_terminals()
}

#[tauri::command(async)]
pub fn terminal_launch_external(
    state: State<'_, AppState>,
    host_id: String,
    backend_id: String,
) -> Result<(), String> {
    let id: ItemId = host_id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let (title, color, address) = {
        let guard = state
            .active
            .lock()
            .map_err(|_| "state lock poisoned".to_owned())?;
        let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
        let (_, host) = active
            .index
            .host(id)
            .ok_or_else(|| "host not found".to_owned())?;
        (
            host.label.to_string(),
            host.environment.tab_color(),
            crate::addresses::address_of(id, host),
        )
    };
    let program = core_platform::helper_program("acorn-tui").ok_or_else(|| {
        "acorn-tui is missing. It comes with Acorn's installers, and connects in other terminals."
            .to_owned()
    })?;
    let spec = LaunchSpec {
        title,
        program,
        args: vec![
            "--vault".into(),
            state.db_path.clone().into_os_string(),
            "connect".into(),
            "--address".into(),
            address.as_str().into(),
            id.to_string().into(),
        ],
        color,
    };
    launch(Terminal::from_id(&backend_id), &spec).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// OpenSSH Export, Built-in SSH Agent, Vault Health, Sync & Backup
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn ssh_config_export(state: State<'_, AppState>) -> Result<String, String> {
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
    let hosts = active.index.complete_hosts();
    let tunnels: Vec<_> = active.index.tunnels().cloned().collect();
    Ok(export_ssh_config(&hosts, &tunnels))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultHealthDto {
    pub findings: Vec<HealthFinding>,
}

#[tauri::command(async)]
pub fn vault_health_audit(state: State<'_, AppState>) -> Result<VaultHealthDto, String> {
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
    let report = active.index.health_report();
    Ok(VaultHealthDto {
        findings: report.findings,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatusDto {
    pub running: bool,
    pub socket_path: Option<String>,
    pub loaded_keys: usize,
}

#[tauri::command]
pub async fn agent_status(state: State<'_, AppState>) -> Result<AgentStatusDto, String> {
    #[cfg(not(unix))]
    let _ = state;
    #[cfg(unix)]
    {
        let guard = state.agent.lock().await;
        if let Some((server, ring)) = guard.as_ref() {
            return Ok(AgentStatusDto {
                running: true,
                socket_path: Some(server.socket_path().display().to_string()),
                loaded_keys: ring.len(),
            });
        }
    }
    Ok(AgentStatusDto {
        running: false,
        socket_path: None,
        loaded_keys: 0,
    })
}

#[tauri::command]
pub async fn agent_start(
    state: State<'_, AppState>,
    chosen: State<'_, crate::vaults::Chosen>,
) -> Result<AgentStatusDto, String> {
    #[cfg(unix)]
    {
        // Held until the agent runs, so a lock in the meantime waits and then stops it.
        let mut slot = state.agent.lock().await;
        // The old one removes its socket when it stops, so it has to go before the new one comes.
        *slot = None;
        let ring = AgentKeyRing::new();
        {
            let mut guard = state
                .active
                .lock()
                .map_err(|_| "state lock poisoned".to_owned())?;
            let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
            active.serve_keys(ring.clone());
        }
        let runtime = core_platform::runtime_dir().map_err(|e| e.to_string())?;
        let sock_path = runtime.join(chosen.agent_socket());
        let server =
            SshAgentServer::bind(sock_path, ring.clone(), None).map_err(|e| e.to_string())?;
        let dto = AgentStatusDto {
            running: true,
            socket_path: Some(server.socket_path().display().to_string()),
            loaded_keys: ring.len(),
        };
        *slot = Some((server, ring));
        Ok(dto)
    }
    #[cfg(not(unix))]
    {
        let _ = (state, chosen);
        Err("built-in Unix SSH agent is currently supported on Unix targets only".into())
    }
}

#[tauri::command]
pub async fn agent_stop(state: State<'_, AppState>) -> Result<AgentStatusDto, String> {
    #[cfg(not(unix))]
    let _ = state;
    #[cfg(unix)]
    {
        if let Some((server, ring)) = state.agent.lock().await.take() {
            if let Ok(mut guard) = state.active.lock()
                && let Some(active) = guard.as_mut()
            {
                active.agent_keys = None;
            }
            ring.clear();
            drop(server);
        }
    }
    Ok(AgentStatusDto {
        running: false,
        socket_path: None,
        loaded_keys: 0,
    })
}

/// A backup holds every key, under a passphrase the page chooses. So the page has to know the master
/// password too: a page that was taken over doesn't, even while the vault is open.
#[tauri::command(async)]
pub fn vault_backup_export(
    state: State<'_, AppState>,
    master_password: String,
    passphrase: String,
    output_path: String,
) -> Result<usize, String> {
    let (master, pass) = (
        SecretString::from(master_password),
        SecretString::from(passphrase),
    );
    backup(&state, &master, &pass, Path::new(&output_path))
}

fn backup(
    state: &AppState,
    master_password: &SecretString,
    passphrase: &SecretString,
    path: &Path,
) -> Result<usize, String> {
    let id = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?
        .as_ref()
        .map(|active| active.info.id)
        .ok_or_else(|| "vault is locked".to_owned())?;
    let (_, header) = state
        .open_store()?
        .get_vault(id)
        .map_err(|e| e.to_string())?;
    unlock_with_password(&header, master_password).map_err(|e| e.to_string())?;

    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    // Checking took a moment. The vault may have been locked meanwhile.
    let active = guard
        .as_ref()
        .filter(|active| active.info.id == id)
        .ok_or_else(|| "vault is locked".to_owned())?;
    let mut items = Vec::new();
    for (m, h) in active.index.hosts() {
        items.push((*m, ItemPayload::Host(h.clone())));
    }
    for (m, c) in active.index.credentials() {
        items.push((*m, ItemPayload::Credential(c.clone())));
    }
    for (m, g) in active.index.groups() {
        items.push((*m, ItemPayload::Group(g.clone())));
    }
    for (m, k) in active.index.known_hosts() {
        items.push((*m, ItemPayload::KnownHost(k.clone())));
    }
    for (m, s) in active.index.snippets() {
        items.push((*m, ItemPayload::Snippet(s.clone())));
    }
    for (m, t) in active.index.tunnels() {
        items.push((*m, ItemPayload::Tunnel(t.clone())));
    }
    let count = items.len();
    let bytes = export_encrypted(&active.info, &items, passphrase).map_err(|e| e.to_string())?;
    write_backup(path, &bytes).map_err(|e| format!("failed to write backup: {e}"))?;
    Ok(count)
}

/// What happened to the items of a backup.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreDto {
    /// Missing, deleted or older here: now as in the backup.
    restored: usize,
    /// The same here already.
    unchanged: usize,
    /// Changed here after the backup. That stays, and the backup's version is next to it as
    /// "… (from backup)".
    newer_here: usize,
}

/// Read a backup, unless it is something else or too big to be one.
fn read_backup(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let failed = |e: std::io::Error| format!("failed to read backup: {e}");
    // Before opening it: opening a pipe waits for somebody to write.
    if !std::fs::metadata(path).map_err(failed)?.is_file() {
        return Err("that is not a file".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(failed)?
        .take(MAX_BACKUP_BYTES as u64 + 1) // one more, so that `import_encrypted` refuses it
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    Ok(bytes)
}

fn restore(state: &AppState, items: &[(ItemMeta, ItemPayload)]) -> Result<RestoreDto, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    let store = state.open_store()?;
    let r = store
        .restore_items(&active.unlocked, items)
        .map_err(|e| format!("nothing was restored: {e}"))?;
    crate::sync::reload(&store, active)?;
    Ok(RestoreDto {
        restored: r.restored,
        unchanged: r.unchanged,
        newer_here: r.newer_here,
    })
}

/// Put back what is in a backup, all or nothing. Never overwrites something newer.
#[tauri::command(async)]
pub fn vault_backup_import(
    state: State<'_, AppState>,
    passphrase: String,
    input_path: String,
) -> Result<RestoreDto, String> {
    crate::remote::must_be_open(&state)?;
    let bytes = read_backup(Path::new(&input_path))?;
    let pw = SecretString::from(passphrase);
    let (_info, items) = import_encrypted(&bytes, &pw).map_err(|e| e.to_string())?;
    restore(&state, &items)
}

#[cfg(test)]
mod tests {
    /// The page reads this very file in its own tests. They once each had their own idea of a
    /// colour, and every theme came without any. `ACORN_WRITE=1` writes it again.
    #[test]
    fn the_page_is_tested_with_themes_as_they_are_sent() {
        let presets = super::themes_list();
        let name = String::from("Grey");
        let grey = "foreground #777777\nbackground #666666\ncursor #ffffff\n".to_owned()
            + &(0..16).fold(String::new(), |all, i| {
                format!("{all}color{i} #6{i:x}6666\n")
            });
        let imported = super::themes_import(name, grey).unwrap();
        let fixed = super::themes_auto_fix_contrast(imported.0.clone());
        assert!(!imported.1.meets_aa && fixed.1.meets_aa);
        let sent = serde_json::json!({ "presets": presets, "imported": imported, "fixed": fixed });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/test/themes.sent.json");
        if std::env::var_os("ACORN_WRITE").is_some() {
            std::fs::write(path, format!("{sent:#}\n")).unwrap();
        }
        let known: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(
            known, sent,
            "run it with ACORN_WRITE=1 and look at what changed"
        );
    }

    use super::*;

    #[test]
    fn a_backup_comes_back_in_the_open_vault_and_a_folder_is_no_backup() {
        let home = std::env::temp_dir().join(format!("acorn-restore-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).expect("home");
        let state = crate::import::tests::open_state(&home);
        // From another vault, as after starting over with a new one.
        let meta = ItemMeta::new(core_domain::VaultId::new(), ItemKind::Snippet);
        let snippet = Snippet {
            label: Label::new("disk").expect("label"),
            command: "df -h".to_owned(),
            description: None,
            tags: Default::default(),
            auto_execute: false,
            newer: core_domain::Newer::default(),
        };
        let items = [(meta, ItemPayload::Snippet(snippet))];
        let count = |r: RestoreDto| (r.restored, r.unchanged, r.newer_here);
        assert_eq!(count(restore(&state, &items).expect("restore")), (1, 0, 0));
        assert_eq!(count(restore(&state, &items).expect("again")), (0, 1, 0));
        let snippets = |s: &AppState| {
            let guard = s.active.lock().expect("lock");
            guard.as_ref().map_or(0, |a| a.index.snippets().count())
        };
        assert_eq!(snippets(&state), 1);
        assert!(read_backup(&home).is_err());

        // Only one byte more than allowed is read, which is enough to refuse it.
        let big = home.join("big.age");
        let file = std::fs::File::create(&big).expect("create");
        file.set_len(MAX_BACKUP_BYTES as u64 + 4096).expect("grow");
        let bytes = read_backup(&big).expect("read");
        assert_eq!(bytes.len(), MAX_BACKUP_BYTES + 1);
        assert!(import_encrypted(&bytes, &SecretString::from("x")).is_err());
        drop(state);
        std::fs::remove_dir_all(&home).expect("clean up");
    }

    #[test]
    fn a_backup_needs_the_master_password() {
        let home = std::env::temp_dir().join(format!("acorn-export-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).expect("home");
        let state = crate::import::tests::open_state(&home);
        let pass = SecretString::from("a passphrase for the file");
        let file = home.join("backup.age");
        for wrong in ["", "wrong", "a passphrase for the file"] {
            let refused = backup(&state, &SecretString::from(wrong), &pass, &file);
            assert_eq!(
                refused,
                Err(core_vault::VaultError::WrongPassword.to_string())
            );
            assert!(!file.exists());
        }
        let master = SecretString::from(crate::import::tests::MASTER);
        backup(&state, &master, &pass, &file).expect("export");
        let bytes = read_backup(&file).expect("read");
        assert!(import_encrypted(&bytes, &pass).is_ok());

        *state.active.lock().expect("lock") = None;
        assert!(backup(&state, &master, &pass, &file).is_err());
        drop(state);
        std::fs::remove_dir_all(&home).expect("clean up");
    }

    #[test]
    fn remote_entry_dto_sets_is_dir_from_kind() {
        let dir = RemoteEntryDto::from(RemoteEntry {
            name: "etc".into(),
            path: "/etc".into(),
            kind: EntryKind::Directory,
            size: 4096,
            permissions: 0o40755,
            modified_at: Some(1_700_000_000),
        });
        assert!(dir.is_dir);
        let json = serde_json::to_value(&dir).expect("serialize RemoteEntryDto");
        assert_eq!(json["is_dir"], true);
        assert_eq!(json["kind"], "directory");

        let file = RemoteEntryDto::from(RemoteEntry {
            name: "hosts".into(),
            path: "/etc/hosts".into(),
            kind: EntryKind::File,
            size: 128,
            permissions: 0o100644,
            modified_at: None,
        });
        assert!(!file.is_dir);
        let file_json = serde_json::to_value(&file).expect("serialize file RemoteEntryDto");
        assert_eq!(file_json["is_dir"], false);
        assert_eq!(file_json["kind"], "file");
    }
}
