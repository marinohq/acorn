//! Which address of a server this computer uses. Here only: another computer stands elsewhere.

use std::collections::HashMap;
use std::sync::RwLock;

use core_domain::{Host, Hostname, ItemId};

static CHOSEN: RwLock<Option<HashMap<ItemId, String>>> = RwLock::new(None);

/// Host id to address, all of them. The page keeps them with its other settings.
#[tauri::command]
pub(crate) fn hosts_use_addresses(chosen: HashMap<String, String>) -> Result<(), String> {
    let chosen = chosen
        .into_iter()
        .filter_map(|(id, address)| Some((id.parse().ok()?, address)))
        .collect();
    *CHOSEN
        .write()
        .map_err(|_| "state lock poisoned".to_owned())? = Some(chosen);
    Ok(())
}

/// The chosen address, as long as the host still has it. Otherwise the main one.
pub(crate) fn address_of(id: ItemId, host: &Host) -> Hostname {
    let chosen = CHOSEN.read().ok();
    let wanted = chosen.as_ref().and_then(|c| c.as_ref()?.get(&id));
    wanted
        .and_then(|w| host.other_addresses.iter().find(|a| a.as_str() == w))
        .unwrap_or(&host.hostname)
        .clone()
}

/// Addresses as the form sends them: without empty ones, doubles and the main one.
pub(crate) fn others(typed: Vec<String>, main: &Hostname) -> Result<Vec<Hostname>, String> {
    let mut out: Vec<Hostname> = Vec::new();
    for text in typed.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        let address = Hostname::new(text).map_err(|e| format!("{text}: {e}"))?;
        let same = |a: &Hostname| a.as_str().eq_ignore_ascii_case(address.as_str());
        if !same(main) && !out.iter().any(same) {
            out.push(address);
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use core_domain::Label;

    use super::*;

    #[test]
    fn only_an_address_the_server_still_has_is_used() {
        let name = |n: &str| Hostname::new(n).unwrap();
        let mut host = Host::new(Label::new("nas").unwrap(), name("nas.lan"));
        host.other_addresses = others(
            vec![" 100.64.0.7 ".into(), String::new(), "NAS.lan".into()],
            &host.hostname,
        )
        .unwrap();
        assert_eq!(host.other_addresses, [name("100.64.0.7")]);
        assert!(others(vec!["not an address".into()], &host.hostname).is_err());

        let id = ItemId::new();
        assert_eq!(address_of(id, &host), name("nas.lan"));
        hosts_use_addresses(HashMap::from([(id.to_string(), "100.64.0.7".to_owned())])).unwrap();
        assert_eq!(address_of(id, &host), name("100.64.0.7"));
        host.other_addresses.clear();
        assert_eq!(address_of(id, &host), name("nas.lan"));
    }
}
