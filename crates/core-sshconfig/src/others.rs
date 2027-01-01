//! Servers saved by other SSH apps: PuTTY and KiTTY (`.reg`), MobaXterm (`.mxtsessions`),
//! WindTerm (`user.sessions`), and any table with headers (`.csv`, which Termius and most password managers write).
//!
//! Only names, addresses, ports, users and folders are read. Passwords and keys in such a file
//! are counted and left alone.

use std::collections::BTreeMap;

use core_domain::{Host, Hostname, Label, Port, Tag, Username};
use serde::Deserialize;

/// Far more servers than anyone exports, and a stop for a file that isn't what it claims.
const MAX_HOSTS: usize = 10_000;

/// What was found in another app's file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtherApp {
    /// Where the file seems to come from, for people to read.
    pub source: &'static str,
    pub hosts: Vec<Host>,
    /// Entries that were left out, and why.
    pub skipped: Vec<String>,
    /// How many entries carried a password or key. None of them was kept.
    pub secrets_ignored: usize,
}

/// One entry before it is checked.
#[derive(Default)]
struct Entry {
    name: String,
    address: String,
    port: String,
    user: String,
    folder: String,
    tags: Vec<String>,
}

impl OtherApp {
    fn new(source: &'static str) -> Self {
        Self {
            source,
            ..Self::default()
        }
    }

    fn add(&mut self, e: Entry) {
        let name = if e.name.trim().is_empty() {
            e.address.trim().to_owned()
        } else {
            e.name.trim().to_owned()
        };
        match host(e, &name) {
            Ok(host) if self.hosts.len() < MAX_HOSTS => self.hosts.push(host),
            Ok(_) => self.skipped.push(format!("{name}: too many servers")),
            Err(why) => self.skipped.push(format!("{name}: {why}")),
        }
    }
}

fn host(e: Entry, name: &str) -> Result<Host, String> {
    // PuTTY users often write `user@server` into the address.
    let (user, address) = match e.address.trim().rsplit_once('@') {
        Some((user, address)) if e.user.trim().is_empty() => (user, address),
        Some((_, address)) => (e.user.trim(), address),
        None => (e.user.trim(), e.address.trim()),
    };
    if address.is_empty() {
        return Err("it has no address".to_owned());
    }
    let hostname = Hostname::new(address).map_err(|e| e.to_string())?;
    let label = Label::new(name).map_err(|e| e.to_string())?;
    let mut host = Host::new(label, hostname);
    if !e.port.trim().is_empty() {
        let port = e.port.trim().parse::<u16>();
        host.port = port
            .ok()
            .and_then(|p| Port::new(p).ok())
            .ok_or_else(|| format!("{} is not a port", e.port.trim()))?;
    }
    if !user.is_empty() {
        host.username = Some(Username::new(user).map_err(|e| e.to_string())?);
    }
    // Folders become tags: they filter the list the same way, and nothing has to be created.
    let folders = e.folder.split(['\\', '/']).map(str::to_owned);
    for tag in folders.chain(e.tags) {
        let tag = tag.trim().to_lowercase().replace(' ', "-");
        host.tags.extend(Tag::new(tag).ok());
    }
    Ok(host)
}

/// Read a file another app wrote. The kind is worked out from its content.
///
/// # Errors
/// A sentence for the user if it is none of the known kinds.
pub fn read_other_app(text: &str) -> Result<OtherApp, String> {
    let text = text.trim_start_matches('\u{feff}');
    if text.contains("\\PuTTY\\Sessions") || text.contains("\\KiTTY\\Sessions") {
        return Ok(putty(text));
    }
    if text
        .lines()
        .any(|l| l.trim_start().starts_with("[Bookmarks"))
    {
        return Ok(mobaxterm(text));
    }
    if let Some(found) = windterm(text) {
        return Ok(found);
    }
    csv(text).ok_or_else(|| {
        "this file isn't from PuTTY, MobaXterm or WindTerm, and isn't a table with a host column".to_owned()
    })
}

/// `%20` and so on, as PuTTY writes names.
fn unescape(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let Some((&b, tail)) = rest.split_first() {
        let hex = (b == b'%')
            .then(|| tail.get(..2))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn putty(text: &str) -> OtherApp {
    let mut found = OtherApp::new("PuTTY");
    let mut open: Option<(Entry, String)> = None;
    let finish = |open: Option<(Entry, String)>, found: &mut OtherApp| {
        let Some((entry, protocol)) = open else {
            return;
        };
        // PuTTY's own template, which has no address unless somebody gave it one.
        if entry.name == "Default Settings" && entry.address.is_empty() {
            return;
        }
        if protocol.is_empty() || protocol == "ssh" {
            found.add(entry);
        } else {
            let name = entry.name;
            found
                .skipped
                .push(format!("{name}: uses {protocol}, not SSH"));
        }
    };
    for line in text.lines().map(str::trim) {
        if let Some(key) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            finish(open.take(), &mut found);
            open = key.rsplit_once("\\Sessions\\").map(|(_, name)| {
                let name = unescape(name);
                (
                    Entry {
                        name,
                        ..Entry::default()
                    },
                    String::new(),
                )
            });
            continue;
        }
        let (Some((entry, protocol)), Some((key, value))) = (open.as_mut(), line.split_once('='))
        else {
            continue;
        };
        let string = || {
            let v = value.trim_matches('"');
            v.replace("\\\\", "\\").replace("\\\"", "\"")
        };
        match key.trim_matches('"') {
            "HostName" => entry.address = string(),
            "UserName" => entry.user = string(),
            "Protocol" => *protocol = string(),
            "PortNumber" => {
                if let Some(n) = value
                    .strip_prefix("dword:")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                {
                    entry.port = n.to_string();
                }
            }
            "Password" if value != "\"\"" => found.secrets_ignored += 1,
            _ => {}
        }
    }
    finish(open, &mut found);
    found
}

/// `name=#109#0%server%22%user%…`: the number after the second `#` is the kind, 0 is SSH.
fn mobaxterm(text: &str) -> OtherApp {
    let mut found = OtherApp::new("MobaXterm");
    let mut folder = String::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            folder.clear();
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if name == "SubRep" {
            value.clone_into(&mut folder);
            continue;
        }
        let Some(data) = value.trim_start().strip_prefix('#') else {
            continue; // ImgNum and the like
        };
        let Some((_, data)) = data.split_once('#') else {
            continue;
        };
        let fields: Vec<&str> = data.split('%').collect();
        let field = |i: usize| fields.get(i).copied().unwrap_or_default().to_owned();
        if field(0) != "0" {
            found.skipped.push(format!("{name}: not an SSH session"));
            continue;
        }
        // MobaXterm writes `<default>` or `[name]` when the user comes from somewhere else.
        let user = field(3);
        found.add(Entry {
            name: name.to_owned(),
            address: field(1),
            port: field(2),
            user: if user.starts_with(['<', '[']) {
                String::new()
            } else {
                user
            },
            folder: folder.clone(),
            tags: Vec::new(),
        });
    }
    found
}

#[derive(Deserialize)]
struct WindTerm {
    #[serde(rename = "session.protocol")]
    protocol: String,
    #[serde(rename = "session.target")]
    target: String,
    #[serde(default, rename = "session.label")]
    label: String,
    #[serde(default, rename = "session.group")]
    group: String,
    #[serde(default, rename = "session.port")]
    port: Option<u32>,
    /// What it signs in with, encrypted for WindTerm.
    #[serde(default, rename = "session.autoLogin")]
    auto_login: String,
}

/// A list of sessions as JSON. The shells of the computer itself are in it too.
fn windterm(text: &str) -> Option<OtherApp> {
    let sessions: Vec<WindTerm> = serde_json::from_str(text).ok()?;
    if sessions.is_empty() {
        return None;
    }
    let mut found = OtherApp::new("WindTerm");
    for s in sessions {
        match s.protocol.as_str() {
            "SSH" => {}
            "Shell" => continue,
            other => {
                let name = if s.label.is_empty() {
                    &s.target
                } else {
                    &s.label
                };
                found.skipped.push(format!("{name}: uses {other}, not SSH"));
                continue;
            }
        }
        if !s.auto_login.is_empty() {
            found.secrets_ignored += 1;
        }
        found.add(Entry {
            name: s.label,
            address: s.target,
            port: s.port.map(|p| p.to_string()).unwrap_or_default(),
            user: String::new(),
            folder: s.group.replace('>', "/"),
            tags: Vec::new(),
        });
    }
    Some(found)
}

fn csv(text: &str) -> Option<OtherApp> {
    let first = text.lines().find(|l| !l.trim().is_empty())?;
    let separator = [',', ';', '\t']
        .into_iter()
        .max_by_key(|c| first.matches(*c).count())?;
    let mut rows = csv_rows(text, separator).into_iter();
    let header: Vec<String> = rows
        .next()?
        .iter()
        .map(|h| h.to_lowercase().replace(|c: char| !c.is_alphanumeric(), ""))
        .collect();
    let column = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
    let address = column(&[
        "hostnameip",
        "hostname",
        "host",
        "address",
        "ip",
        "ipaddress",
        "server",
        "url",
    ])?;
    let name = column(&["label", "name", "title", "alias", "displayname"]);
    let port = column(&["port", "sshport"]);
    let user = column(&["username", "user", "login", "loginusername"]);
    let folder = column(&["groups", "group", "folder", "path"]);
    let tags = column(&["tags", "tag"]);
    let protocol = column(&["protocol", "type"]);
    let secrets: Vec<usize> = header
        .iter()
        .enumerate()
        .filter(|(_, h)| ["password", "sshkey", "privatekey", "passphrase"].contains(&h.as_str()))
        .map(|(i, _)| i)
        .collect();

    let mut found = OtherApp::new("a table");
    for row in rows {
        let get = |i: Option<usize>| i.and_then(|i| row.get(i)).cloned().unwrap_or_default();
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if secrets
            .iter()
            .any(|i| row.get(*i).is_some_and(|c| !c.trim().is_empty()))
        {
            found.secrets_ignored += 1;
        }
        let kind = get(protocol).to_lowercase();
        let raw = get(Some(address));
        if !["", "ssh", "sftp", "host", "server"].contains(&kind.trim()) {
            let shown = if get(name).is_empty() { raw } else { get(name) };
            found.skipped.push(format!("{shown}: uses {kind}, not SSH"));
            continue;
        }
        let plain = raw.trim();
        found.add(Entry {
            name: get(name),
            address: plain.strip_prefix("ssh://").unwrap_or(plain).to_owned(),
            port: get(port),
            user: get(user),
            folder: get(folder),
            tags: get(tags).split([',', ';']).map(str::to_owned).collect(),
        });
    }
    Some(found)
}

/// Rows of a table: fields may be in quotes, and hold separators, line ends and `""`.
fn csv_rows(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            c if c == separator && !quoted => row.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Leave out hosts that are already saved or listed twice: same address, port and user.
#[must_use]
pub fn only_new(hosts: Vec<Host>, existing: &[Host]) -> (Vec<Host>, usize) {
    let key = |h: &Host| {
        (
            h.hostname.as_str().to_lowercase(),
            h.port.get(),
            h.username.as_ref().map(ToString::to_string),
        )
    };
    let mut seen: BTreeMap<_, ()> = existing.iter().map(|h| (key(h), ())).collect();
    let before = hosts.len();
    let new: Vec<Host> = hosts
        .into_iter()
        .filter(|h| seen.insert(key(h), ()).is_none())
        .collect();
    let present = before - new.len();
    (new, present)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(found: &OtherApp) -> Vec<String> {
        found
            .hosts
            .iter()
            .map(|h| {
                let user = h.username.as_ref().map(ToString::to_string);
                let tags: Vec<_> = h.tags.iter().map(ToString::to_string).collect();
                format!(
                    "{}={}@{}:{} [{}]",
                    h.label,
                    user.unwrap_or_default(),
                    h.hostname,
                    h.port.get(),
                    tags.join(" ")
                )
            })
            .collect()
    }

    #[test]
    fn windterm_sessions_become_hosts_and_local_shells_are_left_out() {
        let found = read_other_app(
            r#"[
              {"session.label": "web 1", "session.group": "Work>Web", "session.port": 2222,
               "session.protocol": "SSH", "session.target": "deploy@web1.example.com",
               "session.autoLogin": "bm90IHJlYWw=", "session.uuid": "a"},
              {"session.label": "", "session.port": 22, "session.protocol": "SSH",
               "session.target": "192.0.2.7", "session.autoLogin": ""},
              {"session.label": "switch", "session.protocol": "Telnet",
               "session.target": "192.0.2.8", "session.port": 23},
              {"session.label": "bash", "session.protocol": "Shell",
               "session.target": "/bin/bash"}
            ]"#,
        )
        .unwrap();
        assert_eq!((found.source, found.hosts.len()), ("WindTerm", 2));
        let web = &found.hosts[0];
        assert_eq!(web.label.as_str(), "web 1");
        assert_eq!(web.hostname.as_str(), "web1.example.com");
        assert_eq!(web.port.get(), 2222);
        assert_eq!(web.username.as_ref().unwrap().as_str(), "deploy");
        let tags: Vec<_> = web.tags.iter().map(|t| t.as_str()).collect();
        assert_eq!(tags, ["web", "work"]);
        assert_eq!(found.hosts[1].label.as_str(), "192.0.2.7");
        assert_eq!(found.skipped, ["switch: uses Telnet, not SSH"]);
        assert_eq!(found.secrets_ignored, 1);
    }

    #[test]
    fn json_from_elsewhere_is_no_windterm_file() {
        for text in [
            "[]",
            "[1, 2]",
            r#"[{"a": 1}]"#,
            r#"{"session.target": "x"}"#,
            "[{",
        ] {
            assert!(read_other_app(text).is_err(), "{text}");
        }
    }

    #[test]
    fn putty_sessions() {
        let found = read_other_app(
            "\u{feff}Windows Registry Editor Version 5.00\r\n\r\n\
             [HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\Default%20Settings]\r\n\
             \"HostName\"=\"\"\r\n\"Protocol\"=\"ssh\"\r\n\r\n\
             [HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\Web%20one]\r\n\
             \"HostName\"=\"deploy@web.example\"\r\n\"PortNumber\"=dword:000008ae\r\n\"Protocol\"=\"ssh\"\r\n\r\n\
             [HKEY_CURRENT_USER\\Software\\SimonTatham\\PuTTY\\Sessions\\switch]\r\n\
             \"HostName\"=\"10.0.0.9\"\r\n\"Protocol\"=\"telnet\"\r\n",
        )
        .unwrap();
        assert_eq!(found.source, "PuTTY");
        assert_eq!(show(&found), ["Web one=deploy@web.example:2222 []"]);
        assert_eq!(found.skipped, ["switch: uses telnet, not SSH"]);
    }

    #[test]
    fn mobaxterm_sessions_and_folders() {
        let found = read_other_app(
            "[Bookmarks]\r\nSubRep=\r\nImgNum=42\r\n\
             edge=#109#0%edge.example%22%root%%-1%-1%%%%%0%0%0%%%-1#MobaFont%10\r\n\
             [Bookmarks_1]\r\nSubRep=Home Lab\\Pi\r\nImgNum=41\r\n\
             pi=#109#0%10.0.0.7%2200%<default>%%-1\r\ndesk=#91#4%10.0.0.8%3389%me\r\n",
        )
        .unwrap();
        assert_eq!(
            show(&found),
            [
                "edge=root@edge.example:22 []",
                "pi=@10.0.0.7:2200 [home-lab pi]"
            ]
        );
        assert_eq!(found.skipped, ["desk: not an SSH session"]);
    }

    #[test]
    fn a_table_from_termius_without_its_passwords() {
        let found = read_other_app(
            "Groups,Label,Tags,Hostname/IP,Protocol,Port,Username,Password,SSH_KEY\n\
             Work/EU,\"db, main\",\"pg,prod\",10.1.0.5,ssh,2222,ops,hunter2,\n\
             ,,,web.example,ssh,,,,\n,bad,,web two,ssh,,,,\n,old,,10.1.0.6,telnet,,,,\n",
        )
        .unwrap();
        assert_eq!(
            show(&found),
            [
                "db, main=ops@10.1.0.5:2222 [eu pg prod work]",
                "web.example=@web.example:22 []"
            ]
        );
        assert_eq!((found.secrets_ignored, found.skipped.len()), (1, 2));
        assert!(!format!("{found:?}").contains("hunter2"));
        let semicolons = read_other_app("name;host;user\na;a.example;\"x\"\n").unwrap();
        assert_eq!(show(&semicolons), ["a=x@a.example:22 []"]);
    }

    #[test]
    fn anything_else_is_refused() {
        for text in ["", "hello", "a,b,c\n1,2,3", "{\"hosts\":[]}", "\"", "%"] {
            assert!(read_other_app(text).is_err(), "{text}");
        }
        assert_eq!(unescape("a%2"), "a%2");
        assert_eq!(unescape("%zz%41%"), "%zzA%");
    }

    #[test]
    fn known_servers_are_not_added_twice() {
        let found = read_other_app("host,user\nA.example,x\na.example,x\na.example,y\n").unwrap();
        let (new, present) = only_new(found.hosts.clone(), &found.hosts[2..]);
        assert_eq!((new.len(), present), (1, 2));
    }
}
