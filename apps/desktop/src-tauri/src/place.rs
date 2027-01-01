//! Where a device stands in the network: what it is plugged into. Only for drawing.

use std::sync::Arc;
use std::time::Duration;

use core_domain::{Host, ItemId, ItemPayload, LLDP_COMMAND, Neighbour, parse_lldp};
use core_store::VaultIndex;
use serde::Serialize;
use tauri::State;

use crate::{AppState, HostSummaryDto, host_to_dto, sync};

const MAX_ANSWER: usize = 4 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(15);

/// The device and port as the page sends them. A port without a device says nothing.
pub(crate) fn set(
    host: &mut Host,
    own: Option<ItemId>,
    uplink: Option<&str>,
    port: Option<String>,
) -> Result<(), String> {
    host.uplink = uplink
        .map(str::parse::<ItemId>)
        .transpose()
        .map_err(|e| e.to_string())?;
    if host.uplink.is_some() && host.uplink == own {
        return Err("A device can't be plugged into itself.".to_owned());
    }
    host.uplink_port = port
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty() && host.uplink.is_some());
    Ok(())
}

/// Change only this. The page knows hosts with what their groups give them, so it can't send a
/// whole one back.
#[tauri::command(async)]
pub(crate) fn hosts_place(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
    uplink: Option<String>,
    uplink_port: Option<String>,
) -> Result<HostSummaryDto, String> {
    place(&state, (&id, revision), uplink.as_deref(), uplink_port)
}

fn place(
    state: &AppState,
    (id, revision): (&str, u64),
    uplink: Option<&str>,
    port: Option<String>,
) -> Result<HostSummaryDto, String> {
    let id: ItemId = id
        .parse()
        .map_err(|e: core_domain::ValidationError| e.to_string())?;
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(sync::not_open)?;
    sync::reload_if_changed(state, active)?;
    let now = active.index.host(id);
    let meta = sync::after(now.map(|(m, _)| m), Some(revision))?;
    let mut host = now.ok_or_else(|| "host not found".to_owned())?.1.clone();
    set(&mut host, Some(id), uplink, port)?;
    host.validate().map_err(|e| e.to_string())?;
    let dto = host_to_dto(&meta, &host);
    let payload = ItemPayload::Host(host);
    let store = state.open_store()?;
    store
        .put_item(&active.unlocked, &meta, &payload)
        .map_err(|e| sync::explain(&store, active, &e))?;
    active.index.insert(meta, payload);
    Ok(dto)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NeighbourDto {
    name: String,
    addresses: Vec<String>,
    port: Option<String>,
    interface: String,
    forwards: bool,
    /// The host in the vault that this seems to be.
    host_id: Option<String>,
}

/// Ask a connected server what it is plugged into.
#[tauri::command]
pub(crate) async fn hosts_neighbours(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<NeighbourDto>, String> {
    let session = state
        .sessions
        .lock()
        .await
        .get(&session_id)
        .map(|h| Arc::clone(&h.session))
        .ok_or_else(|| "session not found".to_owned())?;
    let out = session
        .exec_bounded(LLDP_COMMAND, MAX_ANSWER, PATIENCE)
        .await
        .map_err(|e| e.to_string())?;
    let found = parse_lldp(&String::from_utf8_lossy(&out.stdout))
        .filter(|_| out.exit_status == Some(0))
        .ok_or_else(|| why_not(out.exit_status, &out.stderr))?;
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let index = &guard.as_ref().ok_or_else(sync::not_open)?.index;
    Ok(found.into_iter().map(|n| known(index, n)).collect())
}

fn why_not(status: Option<u32>, stderr: &[u8]) -> String {
    let said = String::from_utf8_lossy(stderr).to_lowercase();
    if said.contains("permission") || said.contains("unable to connect") {
        "lldpd is there, but this user may not ask it, or it isn't running. Sign in as root, or \
         add the user to lldpd's group."
            .to_owned()
    } else if matches!(status, Some(126 | 127)) || said.contains("not found") {
        "lldpd isn't installed there. Install the package lldpd, start it and wait half a minute."
            .to_owned()
    } else {
        "This device gave no answer Acorn understands. It works with servers and switches that run \
         lldpd."
            .to_owned()
    }
}

/// By address first. A name is only what the other device says of itself.
fn known(index: &VaultIndex, n: Neighbour) -> NeighbourDto {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let by_address = index.hosts().find(|(_, h)| {
        h.addresses()
            .any(|own| n.addresses.iter().any(|a| same(a, own.as_str())))
    });
    let found = by_address.or_else(|| {
        let short = |name: &str| name.split('.').next().unwrap_or_default().to_owned();
        let mut named = index.hosts().filter(|(_, h)| {
            same(h.label.as_str(), &n.name)
                || same(h.hostname.as_str(), &n.name)
                || same(h.label.as_str(), &short(&n.name))
        });
        // Two of that name: the user has to say which.
        named.next().filter(|_| named.next().is_none())
    });
    NeighbourDto {
        host_id: found.map(|(m, _)| m.id.to_string()),
        name: n.name,
        addresses: n.addresses,
        port: n.port,
        interface: n.interface,
        forwards: n.forwards,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::{Hostname, ItemKind, ItemMeta, Label, Username};

    use super::*;
    use crate::import::tests::open_state;

    #[test]
    fn a_place_changes_nothing_else_and_never_leads_to_itself() {
        let home = std::env::temp_dir().join(format!("acorn-place-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&home).unwrap();
        let state = open_state(&home);
        let add = |label: &str, address: &str| {
            let mut guard = state.active.lock().unwrap();
            let active = guard.as_mut().unwrap();
            let meta = ItemMeta::new(active.info.id, ItemKind::Host);
            let mut host = Host::new(Label::new(label).unwrap(), Hostname::new(address).unwrap());
            host.username = Some(Username::new("ops").unwrap());
            crate::import::store_item(&state, active, meta, ItemPayload::Host(host)).unwrap();
            meta.id.to_string()
        };
        let (switch, web) = (add("core-sw", "192.0.2.1"), add("web", "192.0.2.10"));
        let port = || Some(" Gi1/0/3 ".to_owned());
        let placed = place(&state, (&web, 1), Some(&switch), port()).unwrap();
        assert_eq!(placed.uplink.as_deref(), Some(switch.as_str()));
        assert_eq!(placed.uplink_port.as_deref(), Some("Gi1/0/3"));
        assert_eq!(placed.username.as_deref(), Some("ops"));
        assert!(place(&state, (&web, 1), None, None).is_err(), "older form");
        assert!(place(&state, (&web, 2), Some(&web), None).is_err());
        let gone = place(&state, (&web, 2), None, port()).unwrap();
        assert_eq!((gone.uplink, gone.uplink_port), (None, None));

        let guard = state.active.lock().unwrap();
        let index = &guard.as_ref().unwrap().index;
        let who = |name: &str, address: &str| {
            let n = Neighbour {
                name: name.into(),
                addresses: vec![address.into()],
                ..Neighbour::default()
            };
            known(index, n).host_id
        };
        assert_eq!(who("whatever", "192.0.2.1"), Some(switch.clone()));
        assert_eq!(who("CORE-SW.example.net", ""), Some(switch));
        assert_eq!(who("printer", "192.0.2.77"), None);
        drop(guard);
        drop(state); // Windows deletes no file that is open.
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn says_what_to_do_when_there_is_no_answer() {
        assert!(why_not(Some(127), b"").contains("Install"));
        assert!(why_not(Some(1), b"unable to connect to socket").contains("group"));
        assert!(why_not(Some(0), b"% Invalid input").contains("lldpd"));
    }
}
