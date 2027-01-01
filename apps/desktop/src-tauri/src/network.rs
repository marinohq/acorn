//! Add devices from a private network. Asks the network's own program on this computer, which
//! only reads. Acorn never signs in to these services.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use core_domain::{Host, Hostname, ItemKind, ItemMeta, ItemPayload, Label, Tag};
use core_platform::find_program;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::AppState;
use crate::import::store_item;

const PATIENCE: Duration = Duration::from_secs(5);
/// Far more than a network of thousands needs.
const MAX_STATUS_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NetworkDevice {
    network: &'static str,
    name: String,
    /// What a host would connect to: the network's name for the device, or its address.
    address: String,
    /// The other ways to reach it, to recognise hosts that are already in the vault.
    #[serde(skip)]
    also: Vec<String>,
    os: Option<String>,
    online: bool,
    /// A host in the vault already points at it.
    known: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NetworkDevicesDto {
    /// Networks whose program was found and answered.
    networks: Vec<&'static str>,
    devices: Vec<NetworkDevice>,
    problems: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct TailscaleStatus {
    #[serde(default)]
    backend_state: String,
    #[serde(default)]
    current_tailnet: Option<Tailnet>,
    #[serde(default)]
    peer: Option<std::collections::BTreeMap<String, TailscalePeer>>,
}

#[derive(Deserialize)]
struct Tailnet {
    #[serde(default, rename = "MagicDNSEnabled")]
    magic_dns: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct TailscalePeer {
    #[serde(default)]
    host_name: String,
    #[serde(default, rename = "DNSName")]
    dns_name: String,
    #[serde(default, rename = "OS")]
    os: String,
    #[serde(default, rename = "TailscaleIPs")]
    ips: Option<Vec<String>>,
    #[serde(default)]
    online: bool,
}

fn tailscale(json: &str) -> Result<Vec<NetworkDevice>, String> {
    let status: TailscaleStatus =
        serde_json::from_str(json).map_err(|_| "gave an answer Acorn doesn't understand")?;
    if status.backend_state != "Running" {
        return Err("is not connected".to_owned());
    }
    let names_work = status.current_tailnet.is_some_and(|t| t.magic_dns);
    Ok(status
        .peer
        .unwrap_or_default()
        .into_values()
        .filter_map(|p| {
            let full = p.dns_name.trim_end_matches('.').to_owned();
            // Phones and TVs have no SSH server. Mullvad's exits belong to somebody else.
            if ["ios", "android", "tvos"].contains(&p.os.to_lowercase().as_str())
                || full.ends_with(".mullvad.ts.net")
            {
                return None;
            }
            let mut also = p.ips.unwrap_or_default();
            let short = full.split('.').next().unwrap_or_default().to_owned();
            let name = if short.is_empty() {
                p.host_name
            } else {
                short.clone()
            };
            let address = if names_work && !full.is_empty() {
                full.clone()
            } else {
                also.first()?.clone()
            };
            also.extend([full, short]);
            Some(NetworkDevice {
                network: "Tailscale",
                name,
                address,
                also,
                os: Some(p.os).filter(|os| !os.is_empty()),
                online: p.online,
                known: false,
            })
        })
        .collect())
}

#[derive(Deserialize)]
struct NetbirdStatus {
    peers: NetbirdPeers,
}

#[derive(Deserialize)]
struct NetbirdPeers {
    #[serde(default)]
    details: Option<Vec<NetbirdPeer>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NetbirdPeer {
    #[serde(default)]
    fqdn: String,
    #[serde(default)]
    netbird_ip: String,
    #[serde(default)]
    status: String,
}

fn netbird(json: &str) -> Result<Vec<NetworkDevice>, String> {
    let status: NetbirdStatus =
        serde_json::from_str(json).map_err(|_| "gave an answer Acorn doesn't understand")?;
    Ok(status
        .peers
        .details
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| {
            let ip = p
                .netbird_ip
                .split('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            let address = if p.fqdn.is_empty() {
                ip.clone()
            } else {
                p.fqdn.clone()
            };
            let name = p.fqdn.split('.').next().unwrap_or_default();
            (!address.is_empty()).then(|| NetworkDevice {
                network: "NetBird",
                name: if name.is_empty() {
                    ip.clone()
                } else {
                    name.to_owned()
                },
                address,
                also: vec![ip],
                os: None,
                online: p.status.eq_ignore_ascii_case("connected"),
                known: false,
            })
        })
        .collect())
}

/// What a program prints, unless it takes too long. It runs without a shell.
fn ask(program: &PathBuf, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashing up.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| "could not be started")?;
    let out = child.stdout.take().ok_or("gave no answer")?;
    let (send, answer) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let read = out.take(MAX_STATUS_BYTES).read_to_string(&mut text);
        let _ = send.send(read.map(|_| text));
    });
    let text = answer.recv_timeout(PATIENCE);
    let _ = child.kill();
    let _ = child.wait();
    match text {
        Ok(Ok(text)) if !text.trim().is_empty() => Ok(text),
        Ok(_) => Err("gave no answer; is it running?".to_owned()),
        Err(_) => Err("took too long to answer".to_owned()),
    }
}

/// The Mac App Store and download versions keep the program inside the app.
fn tailscale_program() -> Option<PathBuf> {
    find_program("tailscale").or_else(|| {
        let app = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
        (cfg!(target_os = "macos") && app.is_file()).then_some(app)
    })
}

type Reader = fn(&str) -> Result<Vec<NetworkDevice>, String>;

fn look_around() -> NetworkDevicesDto {
    let mut found = NetworkDevicesDto {
        networks: Vec::new(),
        devices: Vec::new(),
        problems: Vec::new(),
    };
    let programs: [(&'static str, Option<PathBuf>, Reader); 2] = [
        ("Tailscale", tailscale_program(), tailscale),
        ("NetBird", find_program("netbird"), netbird),
    ];
    for (name, program, read) in programs {
        let Some(program) = program else { continue };
        match ask(&program, &["status", "--json"]).and_then(|json| read(&json)) {
            Ok(devices) => {
                found.networks.push(name);
                found.devices.extend(devices);
            }
            Err(problem) => found.problems.push(format!("{name} {problem}")),
        }
    }
    found
        .devices
        .sort_by_key(|d| (!d.online, d.name.to_lowercase()));
    found
}

fn mark_known<'a>(devices: &mut [NetworkDevice], hosts: impl Iterator<Item = &'a Host>) {
    let names: Vec<String> = hosts
        .flat_map(Host::addresses)
        .map(|a| a.as_str().to_lowercase())
        .collect();
    for d in devices {
        d.known = std::iter::once(&d.address)
            .chain(&d.also)
            .any(|a| !a.is_empty() && names.contains(&a.to_lowercase()));
    }
}

/// Devices in the networks this computer is in. Nothing is saved.
#[tauri::command(async)]
pub(crate) fn network_devices(state: State<'_, AppState>) -> Result<NetworkDevicesDto, String> {
    crate::remote::must_be_open(&state)?;
    // Before taking the lock: the programs may need seconds.
    let mut found = look_around();
    let guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_ref().ok_or_else(|| "vault is locked".to_owned())?;
    mark_known(&mut found.devices, active.index.hosts().map(|(_, h)| h));
    Ok(found)
}

/// Save the chosen devices as hosts. The list is asked for again, so the webview can only
/// choose from it, not add to it.
#[tauri::command(async)]
pub(crate) fn network_import(
    state: State<'_, AppState>,
    addresses: Vec<String>,
) -> Result<usize, String> {
    crate::remote::must_be_open(&state)?;
    save(&state, look_around().devices, &addresses)
}

fn save(
    state: &AppState,
    mut devices: Vec<NetworkDevice>,
    addresses: &[String],
) -> Result<usize, String> {
    let mut guard = state
        .active
        .lock()
        .map_err(|_| "state lock poisoned".to_owned())?;
    let active = guard.as_mut().ok_or_else(|| "vault is locked".to_owned())?;
    crate::sync::reload_if_changed(state, active)?;
    mark_known(&mut devices, active.index.hosts().map(|(_, h)| h));
    let mut saved = 0;
    for d in devices {
        if d.known || !addresses.contains(&d.address) {
            continue;
        }
        let hostname = Hostname::new(&d.address).map_err(|e| e.to_string())?;
        let label = Label::new(&d.name)
            .or_else(|_| Label::new(&d.address))
            .map_err(|e| e.to_string())?;
        let mut host = Host::new(label, hostname);
        host.tags.extend(Tag::new(d.network.to_lowercase()).ok());
        let meta = ItemMeta::new(active.info.id, ItemKind::Host);
        store_item(state, active, meta, ItemPayload::Host(host))?;
        saved += 1;
    }
    Ok(saved)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const TAILNET: &str = r#"{"BackendState":"Running","CurrentTailnet":{"MagicDNSEnabled":true},
      "Self":{"HostName":"me"},"Peer":{
      "a":{"HostName":"NAS","DNSName":"nas.tail1.ts.net.","OS":"linux","TailscaleIPs":["100.64.0.2","fd7a::2"],"Online":true},
      "b":{"HostName":"localhost","DNSName":"phone.tail1.ts.net.","OS":"iOS","TailscaleIPs":["100.64.0.3"],"Online":true},
      "c":{"HostName":"se-sto","DNSName":"se-sto.mullvad.ts.net.","OS":"","TailscaleIPs":["100.64.0.4"],"Online":true},
      "d":{"HostName":"old-pc","DNSName":"","OS":"windows","TailscaleIPs":["100.64.0.5"],"Online":false}}}"#;

    #[test]
    fn tailscale_devices_that_could_have_ssh() {
        let d = tailscale(TAILNET).unwrap();
        let got: Vec<_> = d
            .iter()
            .map(|d| (d.name.as_str(), d.address.as_str(), d.online))
            .collect();
        assert_eq!(
            got,
            [
                ("nas", "nas.tail1.ts.net", true),
                ("old-pc", "100.64.0.5", false)
            ]
        );
        let without_names =
            TAILNET.replace("\"MagicDNSEnabled\":true", "\"MagicDNSEnabled\":false");
        assert_eq!(tailscale(&without_names).unwrap()[0].address, "100.64.0.2");
    }

    #[test]
    fn a_network_that_is_off_or_strange_says_so() {
        assert_eq!(
            tailscale(r#"{"BackendState":"Stopped","Peer":null}"#),
            Err("is not connected".to_owned())
        );
        assert!(tailscale("not json").is_err());
        assert!(netbird("{}").is_err());
    }

    #[test]
    fn netbird_devices() {
        let d = netbird(
            r#"{"peers":{"total":2,"details":[
              {"fqdn":"db.netbird.cloud","netbirdIp":"100.90.0.2","status":"Connected"},
              {"fqdn":"","netbirdIp":"100.90.0.3/16","status":"Idle"}]}}"#,
        )
        .unwrap();
        assert_eq!((d[0].name.as_str(), d[0].online), ("db", true));
        assert_eq!((d[1].address.as_str(), d[1].online), ("100.90.0.3", false));
    }

    #[test]
    fn a_host_saved_under_any_of_its_names_is_known() {
        let host = |name: &str| Host::new(Label::new("x").unwrap(), Hostname::new(name).unwrap());
        for name in ["100.64.0.2", "NAS", "nas.tail1.ts.net"] {
            let mut d = tailscale(TAILNET).unwrap();
            mark_known(&mut d, [host(name)].iter());
            assert_eq!((d[0].known, d[1].known), (true, false), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_hangs_is_given_up_on() {
        let sh = PathBuf::from("/bin/sh");
        assert_eq!(ask(&sh, &["-c", "echo hi"]).unwrap(), "hi\n");
        assert!(ask(&sh, &["-c", "exit 1"]).is_err());
        let start = std::time::Instant::now();
        assert!(ask(&sh, &["-c", "exec sleep 30"]).is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
