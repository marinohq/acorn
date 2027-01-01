//! What a server says about the devices it is plugged into.
//!
//! Switches, routers and access points tell their neighbours who they are, over LLDP
//! (IEEE 802.1AB). A server that runs `lldpd` knows them. Anybody on the same cable can send such
//! a message, so it is only ever shown and never acted on without the user.

use serde::Serialize;
use serde_json::Value;

use crate::message::invisible;

/// Ask `lldpd`. Changes nothing. The folders are where it lies when a command gets a short `PATH`.
pub const LLDP_COMMAND: &str =
    "sh -c 'PATH=$PATH:/usr/local/sbin:/usr/sbin:/sbin; exec lldpcli -f json0 show neighbors'";

/// More than a device has ports. A hostile answer could name any number.
const MAX_NEIGHBOURS: usize = 1024;
const MAX_ADDRESSES: usize = 16;
const MAX_TEXT: usize = 128;

/// A device at the other end of a cable.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Neighbour {
    pub name: String,
    /// Where it can be managed. It may have none.
    pub addresses: Vec<String>,
    /// Its port, as it calls it.
    pub port: Option<String>,
    /// The network card here.
    pub interface: String,
    /// It passes on what others send, as switches, routers and access points do.
    pub forwards: bool,
}

/// Read the answer to [`LLDP_COMMAND`]. `None` if it is something else.
#[must_use]
pub fn parse_lldp(json: &str) -> Option<Vec<Neighbour>> {
    let root: Value = serde_json::from_str(json).ok()?;
    let lldp = root.get("lldp")?;
    let mut found = Vec::new();
    for interface in list(lldp)
        .iter()
        .flat_map(|l| items(l, "interface"))
        .take(MAX_NEIGHBOURS)
    {
        for chassis in items(interface, "chassis") {
            if found.len() == MAX_NEIGHBOURS {
                return Some(found);
            }
            let port = items(interface, "port").next();
            let addresses: Vec<_> = items(chassis, "mgmt-ip")
                .filter_map(text)
                .take(MAX_ADDRESSES)
                .collect();
            let id = || items(chassis, "id").find_map(text);
            let Some(name) = items(chassis, "name")
                .find_map(text)
                .or_else(|| addresses.first().cloned())
                .or_else(id)
            else {
                continue;
            };
            let forwards = items(chassis, "capability").any(|c| {
                let kind = c.get("type").and_then(Value::as_str).unwrap_or_default();
                c.get("enabled").and_then(Value::as_bool) == Some(true)
                    && ["Bridge", "Router", "Wlan"].contains(&kind)
            });
            found.push(Neighbour {
                name,
                port: port.and_then(port_name),
                interface: interface
                    .get("name")
                    .and_then(Value::as_str)
                    .and_then(clean)
                    .unwrap_or_default(),
                addresses,
                forwards,
            });
        }
    }
    Some(found)
}

/// A card's address says nothing to anybody. What the owner wrote on the port does.
fn port_name(port: &Value) -> Option<String> {
    items(port, "id")
        .filter(|id| id.get("type").and_then(Value::as_str) != Some("mac"))
        .find_map(text)
        .or_else(|| items(port, "descr").find_map(text))
}

fn list(v: &Value) -> &[Value] {
    v.as_array()
        .map_or_else(|| std::slice::from_ref(v), Vec::as_slice)
}

fn items<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).map(list).unwrap_or_default().iter()
}

fn text(v: &Value) -> Option<String> {
    clean(v.get("value").unwrap_or(v).as_str()?)
}

fn clean(s: &str) -> Option<String> {
    let s: String = s
        .chars()
        .filter(|c| !c.is_control() && !invisible(*c))
        .take(MAX_TEXT)
        .collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ANSWER: &str = include_str!("../tests/lldp-neighbours.json");

    #[test]
    fn a_name_cant_look_like_another_one() {
        assert_eq!(clean("sw\u{202e}1-eroc\u{200b}").unwrap(), "sw1-eroc");
    }

    #[test]
    fn a_flood_of_devices_or_addresses_is_cut_off() {
        let chassis = vec![serde_json::json!({"name": [{"value": "x"}]}); MAX_NEIGHBOURS * 3];
        let addresses = vec![serde_json::json!({"value": "192.0.2.1"}); MAX_ADDRESSES * 3];
        let read = |chassis: Value| {
            let answer = serde_json::json!({"lldp": [{"interface": [{"chassis": chassis}]}]});
            parse_lldp(&answer.to_string()).unwrap()
        };
        assert_eq!(read(chassis.into()).len(), MAX_NEIGHBOURS);
        let one = read(serde_json::json!([{"mgmt-ip": addresses}]));
        assert_eq!(one[0].addresses.len(), MAX_ADDRESSES);
    }

    #[test]
    fn a_switch_says_who_it_is_and_which_port() {
        let found = parse_lldp(ANSWER).unwrap();
        assert_eq!(
            found,
            [Neighbour {
                name: "core-sw".into(),
                addresses: vec!["192.0.2.1".into()],
                port: Some("Gi1/0/3".into()),
                interface: "srv0".into(),
                forwards: true,
            }]
        );
    }

    #[test]
    fn nobody_there_is_not_an_error_and_anything_else_is() {
        assert_eq!(parse_lldp(r#"{"lldp":[{}]}"#), Some(vec![]));
        assert_eq!(parse_lldp(r#"{"lldp":{}}"#), Some(vec![]));
        for bad in ["", "lldpcli: not found", "[]", "{}"] {
            assert_eq!(parse_lldp(bad), None, "{bad}");
        }
    }

    /// Anybody on the cable writes these.
    #[test]
    fn hostile_names_are_cut_and_cleaned() {
        let long = "x".repeat(5000);
        let answer = format!(
            r#"{{"lldp":[{{"interface":[{{"name":"e","chassis":[{{"name":[{{"value":"a\u001b[31m\n{long}"}}]}}],"port":[{{"id":[{{"type":"mac","value":"00:11"}}]}}]}},{{"chassis":[{{"id":7}}]}}]}}]}}"#
        );
        let found = parse_lldp(&answer).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name.len(), MAX_TEXT);
        assert!(!found[0].name.chars().any(char::is_control));
        assert_eq!(found[0].port, None);
    }
}
