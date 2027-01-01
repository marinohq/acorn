//! Servers in a message somebody sent: "the new box is 192.0.2.10, user root".
//!
//! Rules guess, so the user confirms. A password is only taken where nothing is unclear: it has a
//! label with `:` or `=`, and nothing follows it. A wrong one that looks right is worse than none.
//! The message may come from an attacker. Reading it never connects to anything.

use std::net::{Ipv4Addr, Ipv6Addr};

use secrecy::SecretString;
use zeroize::{Zeroize, Zeroizing};

use crate::{Hostname, Port, QuickConnect, Username};

/// Longer than any message with a login in it.
const MAX_CHARS: usize = 20_000;
const MAX_SERVERS: usize = 50;
const MAX_PASSWORD: usize = 256;

/// One server found in a message.
#[derive(Clone, Debug)]
pub struct FoundServer {
    pub hostname: Hostname,
    pub port: Port,
    pub username: Option<Username>,
    pub password: Option<SecretString>,
}

const USER: &[&str] = &[
    "username",
    "user name",
    "user",
    "login",
    "اسم المستخدم",
    "المستخدم",
    "اليوزر",
    "يوزر",
    "الدخول",
];
const PASSWORD: &[&str] = &[
    "password",
    "passwd",
    "pass",
    "pwd",
    "pw",
    "كلمة المرور",
    "كلمة السر",
    "الرقم السري",
    "الباسورد",
    "باسورد",
    "باس",
];
const PORT: &[&str] = &["port", "المنفذ", "بورت"];
const HOST: &[&str] = &[
    "hostname",
    "host",
    "server",
    "address",
    "ip",
    "السيرفر",
    "العنوان",
];
/// Accounts that servers come with. Only these are taken without a label.
const KNOWN_USERS: &[&str] = &[
    "root",
    "admin",
    "administrator",
    "ubuntu",
    "debian",
    "ec2-user",
    "centos",
    "fedora",
    "rocky",
    "almalinux",
    "opc",
    "pi",
];
const FILLERS: &[&str] = &["is", "as", "name", "with", "هو", "هي", "بـ", "ب"];
/// Words after "user" or "login" that are no names.
const NOT_NAMES: &[&str] = &[
    "the",
    "a",
    "an",
    "and",
    "or",
    "for",
    "to",
    "on",
    "in",
    "at",
    "same",
    "access",
    "details",
    "info",
    "password",
    "pass",
    "me",
    "your",
    "my",
    "it",
    "this",
    "that",
    "credentials",
    "via",
    "using",
    "key",
];
/// Endings of files that look like names of servers.
const FILES: &[&str] = &[
    "pem", "pub", "ppk", "key", "txt", "conf", "cfg", "ini", "log", "json", "yml", "yaml", "pdf",
    "png", "jpg", "gz",
];

/// Every server in `message`, with what is said about it.
#[must_use]
pub fn read_message(message: &str) -> Vec<FoundServer> {
    // It can hold a password, so the copies are wiped. As large as it gets, or growing would leave
    // some behind.
    let mut text = Zeroizing::new(String::with_capacity(message.len()));
    text.extend(message.chars().take(MAX_CHARS).filter(|c| !invisible(*c)));
    let mut lines: Vec<Line> = text.lines().map(|l| Line::new(without_sender(l))).collect();
    // Without any server, a lone "deploy@srv.example.com" may be one after all.
    if lines.iter().all(|l| l.servers().is_empty()) {
        for line in &mut lines {
            line.mail_counts = true;
        }
    }
    let mut out: Vec<FoundServer> = Vec::new();
    for (scope, own_password) in scopes(&lines) {
        if let Some(server) = read_scope(scope, own_password)
            && !out
                .iter()
                .any(|o| o.hostname == server.hostname && o.port == server.port)
        {
            out.push(server);
        }
        if out.len() == MAX_SERVERS {
            break;
        }
    }
    out
}

/// Marks for the direction of text, which chat programs put around names and numbers. With them one
/// name can look like another.
pub(crate) fn invisible(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        || (c.is_control() && !matches!(c, '\n' | '\t'))
}

/// `[12/03, 14:22] Sam: text` is `text`.
fn without_sender(line: &str) -> &str {
    let Some((_, rest)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) else {
        return line;
    };
    match rest.split_once(": ") {
        Some((name, text)) if name.chars().count() <= 40 => text,
        _ => rest,
    }
}

/// A line as it is, and one to search in: ASCII digits and small letters, the same length.
struct Line {
    raw: Vec<char>,
    plain: Vec<char>,
    /// Whether `name@example.com` is a server here, with nothing that says so.
    mail_counts: bool,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.raw.zeroize();
        self.plain.zeroize();
    }
}

impl Line {
    fn new(text: &str) -> Self {
        let mut raw = Vec::with_capacity(text.len());
        raw.extend(text.chars());
        let plain = raw
            .iter()
            .map(|c| ascii_digit(*c).to_ascii_lowercase())
            .collect();
        Self {
            raw,
            plain,
            mail_counts: false,
        }
    }

    /// Words with their place.
    fn words(&self, from: usize) -> impl Iterator<Item = (usize, String)> {
        let mut at = from;
        std::iter::from_fn(move || {
            let gap = |c: &char| c.is_whitespace() || *c == '،';
            at += self.plain.get(at..)?.iter().take_while(|c| gap(c)).count();
            let word: String = self
                .plain
                .get(at..)?
                .iter()
                .take_while(|c| !gap(c))
                .collect();
            let start = at;
            at += word.chars().count();
            (!word.is_empty()).then_some((start, word))
        })
    }

    fn servers(&self) -> Vec<(usize, QuickConnect)> {
        self.words(0)
            .filter_map(|(at, w)| Some((at, server_in(&w)?)))
            .filter(|(at, s)| !self.is_mail(*at, s))
            .map(|(at, s)| (at, self.as_written(at, s)))
            .collect()
    }

    /// Whether this is more likely somebody's email address than a login.
    fn is_mail(&self, at: usize, server: &QuickConnect) -> bool {
        let Some(user) = &server.username else {
            return false;
        };
        let said = self.after(HOST).iter().any(|(start, _)| *start == at)
            || self
                .words(0)
                .take_while(|(start, _)| *start < at)
                .any(|(_, w)| matches!(w.as_str(), "ssh" | "sftp" | "scp"))
            || self.plain[at..].starts_with(&['s', 's', 'h', ':'])
            || self.plain[at..].starts_with(&['s', 'f', 't', 'p', ':']);
        !self.mail_counts
            && !said
            && server.port == Port::default()
            && server
                .hostname
                .as_str()
                .parse::<std::net::IpAddr>()
                .is_err()
            && !KNOWN_USERS.contains(&user.as_str())
    }

    /// Names on a server can have capitals, which [`Self::plain`] has lost.
    fn as_written(&self, at: usize, mut server: QuickConnect) -> QuickConnect {
        if let Some(user) = &server.username {
            let word: Vec<char> = self.raw[at..]
                .iter()
                .copied()
                .take_while(|c| !c.is_whitespace())
                .collect();
            let length = user.as_str().chars().count();
            let written = word
                .iter()
                .rposition(|c| *c == '@')
                .and_then(|end| word.get(end.checked_sub(length)?..end))
                .map(|name| name.iter().collect::<String>());
            if let Some(name) = written.and_then(|n| Username::new(n).ok()) {
                server.username = Some(name);
            }
        }
        server
    }

    /// Where the text after each of these labels starts, and whether a `:` or `=` stands between.
    fn after(&self, labels: &[&str]) -> Vec<(usize, bool)> {
        let word = |i: usize| {
            self.plain
                .get(i)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_')
        };
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.plain.len() {
            let found = (i == 0 || !word(i - 1))
                .then(|| {
                    labels.iter().find_map(|l| {
                        let label: Vec<char> = l.chars().collect();
                        let end = i + label.len();
                        (self.plain[i..].starts_with(&label) && !word(end)).then_some(end)
                    })
                })
                .flatten();
            let Some(end) = found else {
                i += 1;
                continue;
            };
            let spaces = |from: usize| {
                from + self.plain[from..]
                    .iter()
                    .take_while(|c| c.is_whitespace())
                    .count()
            };
            let mut at = spaces(end);
            let marked = matches!(self.plain.get(at), Some(':' | '='));
            if marked {
                at = spaces(at + 1);
            }
            out.push((at, marked));
            i = end;
        }
        out
    }
}

fn ascii_digit(c: char) -> char {
    let zero = match c {
        '\u{660}'..='\u{669}' => 0x660,
        '\u{6f0}'..='\u{6f9}' => 0x6f0,
        _ => return c,
    };
    char::from_digit(c as u32 - zero, 10).unwrap_or(c)
}

/// `user@host:port`, if the host is clearly one.
fn server_in(word: &str) -> Option<QuickConnect> {
    let word = word
        .trim_start_matches(['(', '<', '"', '\'', '`'])
        .trim_end_matches([')', '>', '"', '\'', '`', ',', ';', '.', ':', '!', '?']);
    let word = ["ssh://", "sftp://"]
        .iter()
        .find_map(|s| word.strip_prefix(s))
        .unwrap_or(word);
    if word.contains("://") {
        return None;
    }
    let found = QuickConnect::parse(word).ok()?;
    is_address(found.hostname.as_str()).then_some(found)
}

/// Letters of other alphabets can look the same, so only ASCII names count.
fn is_address(host: &str) -> bool {
    if host.parse::<Ipv4Addr>().is_ok() || host.parse::<Ipv6Addr>().is_ok() {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && labels.last().is_some_and(|end| {
            end.len() >= 2 && end.chars().all(|c| c.is_ascii_alphabetic()) && !FILES.contains(end)
        })
}

/// The lines that belong to each server, and whether a password in them is surely its own.
fn scopes(lines: &[Line]) -> Vec<(&[Line], bool)> {
    let with_server = |ls: &[Line]| ls.iter().filter(|l| !l.servers().is_empty()).count();
    if with_server(lines) <= 1 {
        return vec![(lines, true)];
    }
    let blocks: Vec<&[Line]> = lines
        .split(|l| l.raw.iter().all(|c| c.is_whitespace()))
        .filter(|b| !b.is_empty())
        .collect();
    if blocks.iter().all(|b| with_server(b) <= 1) {
        return blocks.into_iter().map(|b| (b, true)).collect();
    }
    let starts: Vec<usize> = (0..lines.len())
        .filter(|i| !lines[*i].servers().is_empty())
        .collect();
    // One line each: "web1 192.0.2.1 root". Otherwise a password may belong to the one above.
    let own_lines = starts.iter().all(|i| user_in(&lines[*i..=*i]).is_some());
    starts
        .iter()
        .enumerate()
        .map(|(n, from)| {
            let to = starts.get(n + 1).copied().unwrap_or(lines.len());
            if own_lines {
                (&lines[*from..=*from], true)
            } else {
                (&lines[*from..to], false)
            }
        })
        .collect()
}

fn read_scope(scope: &[Line], own_password: bool) -> Option<FoundServer> {
    let all: Vec<QuickConnect> = scope
        .iter()
        .flat_map(|l| l.servers().into_iter().map(|(_, s)| s))
        .collect();
    // "Jump over a to b, password: x": whose is it?
    let several = all.iter().any(|s| s.hostname != all[0].hostname);
    // The one after "ssh" is meant, then one with a user, then the first.
    let after_ssh = scope.iter().find_map(|l| {
        let (at, _) = l.words(0).find(|(_, w)| w == "ssh")?;
        l.servers().into_iter().find(|(s, _)| *s > at)
    });
    let server = after_ssh
        .map(|(_, s)| s)
        .or_else(|| all.iter().find(|s| s.username.is_some()).cloned())
        .or_else(|| all.first().cloned())?;
    let port = if server.port == Port::default() {
        port_in(scope).unwrap_or_default()
    } else {
        server.port
    };
    Some(FoundServer {
        username: server.username.or_else(|| user_in(scope)),
        hostname: server.hostname,
        port,
        password: (own_password && !several)
            .then(|| password_in(scope))
            .flatten(),
    })
}

fn port_in(scope: &[Line]) -> Option<Port> {
    let number = |w: &str| {
        let digits: String = w.chars().take_while(char::is_ascii_digit).collect();
        Port::new(digits.parse().ok()?).ok()
    };
    scope.iter().find_map(|l| {
        let option = l.words(0).skip_while(|(_, w)| w != "-p").nth(1);
        l.after(PORT)
            .into_iter()
            .filter_map(|(at, _)| l.words(at).next())
            .chain(option)
            .find_map(|(_, w)| number(&w))
    })
}

fn user_in(scope: &[Line]) -> Option<Username> {
    let name = |line: &Line, at: usize| {
        let (start, word) = line
            .words(at)
            .find(|(_, w)| !FILLERS.contains(&w.as_str()))?;
        let length = word.split('/').next().unwrap_or_default().chars().count();
        // As it was written: names on a server can have capitals.
        let text: String = line.raw[start..start + length].iter().collect();
        let text = text.trim_matches([',', ';', '.', ':', '"', '\'', '`', '(', ')', '!']);
        let fits = text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && text.is_ascii()
            && !NOT_NAMES.contains(&text.to_ascii_lowercase().as_str())
            && server_in(text).is_none();
        fits.then(|| Username::new(text).ok()).flatten()
    };
    let labelled = scope
        .iter()
        .find_map(|l| l.after(USER).into_iter().find_map(|(at, _)| name(l, at)));
    labelled.or_else(|| {
        scope.iter().flat_map(|l| l.words(0)).find_map(|(_, w)| {
            let first = w.split('/').next().unwrap_or_default();
            let first = first.trim_matches([',', ';', '.', ':', '(', ')']);
            KNOWN_USERS
                .contains(&first)
                .then(|| Username::new(first).ok())
                .flatten()
        })
    })
}

fn password_in(scope: &[Line]) -> Option<SecretString> {
    let mut found: Option<String> = None;
    for line in scope {
        let mut read_to = 0;
        for (at, marked) in line.after(PASSWORD) {
            // The word can be part of a password.
            if at <= read_to {
                continue;
            }
            // Two of them, or one that is unclear: somebody has to look.
            let (value, end) = marked.then(|| clear_value(line, at)).flatten()?;
            read_to = end;
            if found.as_ref().is_some_and(|f| *f != value) {
                return None;
            }
            found = Some(value);
        }
    }
    found.map(SecretString::from)
}

/// The value at `at`, if it is clear where it ends.
fn clear_value(line: &Line, at: usize) -> Option<(String, usize)> {
    let rest = line.raw.get(at..)?;
    let (value, end): (String, usize) = match rest.first()? {
        quote @ ('"' | '\'') => {
            let inside = &rest[1..];
            let end = inside.iter().position(|c| c == quote)?;
            (inside[..end].iter().collect(), at + end + 1)
        }
        _ => {
            let length = rest.iter().take_while(|c| !c.is_whitespace()).count();
            let next = at + length;
            if let Some((start, _)) = line.words(next).next() {
                let labels = [USER, PORT, HOST, PASSWORD].concat();
                let begins = Line {
                    raw: line.raw[start..].to_vec(),
                    plain: line.plain[start..].to_vec(),
                    mail_counts: false,
                };
                let is_label = labels.iter().any(|l| {
                    let l: Vec<char> = l.chars().collect();
                    begins.plain.starts_with(&l)
                        && !begins
                            .plain
                            .get(l.len())
                            .is_some_and(|c| c.is_alphanumeric())
                });
                if !is_label {
                    return None;
                }
            }
            let value: String = rest[..length].iter().collect();
            // The end of a sentence, or part of the password.
            if value.ends_with([',', '.', ';', ')']) {
                return None;
            }
            (value, next)
        }
    };
    let fake = ["same", "none", "n/a", "-", "tbd"];
    let clear = (1..=MAX_PASSWORD).contains(&value.chars().count())
        && !fake.contains(&value.to_ascii_lowercase().as_str())
        && !value.chars().all(|c| matches!(c, '*' | '•' | '.' | 'x' | 'X'))
        && !(value.starts_with('<') && value.ends_with('>'))
        // Typed on another keyboard than the login expects? Can't be told.
        && value.chars().all(|c| ascii_digit(c) == c);
    clear.then_some((value, end))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;

    type Expected<'a> = (&'a str, u16, Option<&'a str>, Option<&'a str>);

    fn check(message: &str, expected: &[Expected]) {
        let found = read_message(message);
        let found: Vec<Expected> = found
            .iter()
            .map(|f| {
                (
                    f.hostname.as_str(),
                    f.port.get(),
                    f.username.as_ref().map(Username::as_str),
                    f.password.as_ref().map(ExposeSecret::expose_secret),
                )
            })
            .collect();
        assert_eq!(found, expected, "{message:?}");
    }

    #[test]
    fn reads_messages_as_people_write_them() {
        let root = Some("root");
        check(
            "ssh root@203.0.113.7 -p 2222\npass: Xk9#mQ2v",
            &[("203.0.113.7", 2222, root, Some("Xk9#mQ2v"))],
        );
        check(
            "IP: 198.51.100.4\nUser: admin\nPassword: Tr0ub4dor&3",
            &[("198.51.100.4", 22, Some("admin"), Some("Tr0ub4dor&3"))],
        );
        check(
            "hey the new box is 192.0.2.10, login ubuntu / hunter2!",
            &[("192.0.2.10", 22, Some("ubuntu"), None)],
        );
        check(
            "السيرفر 203.0.113.20\nاليوزر root\nالباسورد Abc@1234",
            &[("203.0.113.20", 22, root, None)],
        );
        check(
            "عنوان السيرفر: 198.51.100.9 المنفذ: 2200\nاسم المستخدم: deploy\nكلمة المرور: ق7#kLm",
            &[("198.51.100.9", 2200, Some("deploy"), Some("ق7#kLm"))],
        );
        check(
            "السيرفر ٢٠٣.٠.١١٣.٥ بورت ٢٢٢٢ يوزر root باس P@ss12",
            &[("203.0.113.5", 2222, root, None)],
        );
        check(
            "web1 192.0.2.1 root/aaa111\nweb2 192.0.2.2 root/bbb222",
            &[("192.0.2.1", 22, root, None), ("192.0.2.2", 22, root, None)],
        );
        check(
            "db.example.com:5432 postgres/secret, and ssh on 192.0.2.60 root/toor",
            &[("192.0.2.60", 22, root, None)],
        );
        check(
            "Host 2001:db8::15 user root pw: zzTop9",
            &[("2001:db8::15", 22, root, Some("zzTop9"))],
        );
        check(
            "[12/03, 14:22] Sam: 192.0.2.33\n[12/03, 14:22] Sam: root\n[12/03, 14:23] Sam: Qwe!98zx",
            &[("192.0.2.33", 22, root, None)],
        );
        check(
            "يا هلا، هذا السيرفر الجديد srv1.example.net والدخول بـ root والرقم السري هو 99aaBB",
            &[("srv1.example.net", 22, root, None)],
        );
        check(
            "ssh -i key.pem ec2-user@ec2-203-0-113-25.compute.example.com",
            &[(
                "ec2-203-0-113-25.compute.example.com",
                22,
                Some("ec2-user"),
                None,
            )],
        );
        check(
            "192.0.2.90:2022\nroot\nR3d*Blue",
            &[("192.0.2.90", 2022, root, None)],
        );
        check(
            "Server: vps.example.org Login: Sara Pass: 'my pass'",
            &[("vps.example.org", 22, Some("Sara"), Some("my pass"))],
        );
        check(
            "restart nginx on 192.0.2.44 please, it uses version 1.24.0.1",
            &[("192.0.2.44", 22, None, None)],
        );
        check(
            "IP 192.0.2.12 (internal 10.0.0.12) root pass=Lm0n$",
            &[("192.0.2.12", 22, root, None)],
        );
    }

    #[test]
    fn a_password_that_is_unclear_is_left_out() {
        let none = |m: &str| {
            let found = read_message(m);
            assert_eq!(found.len(), 1, "{m:?}");
            assert!(found[0].password.is_none(), "{m:?}");
        };
        none("user is root on db.example.com, password is the same as last time");
        none("password for 192.0.2.50 is Summer 2026! (user root)");
        none("change the password from old123 to New456 on 192.0.2.77 user admin");
        none("192.0.2.1 password: Summer 2026!");
        none("192.0.2.1 password: my ipad rocks");
        none("192.0.2.1 password: open portal now");
        none("192.0.2.1 password: abc123.");
        none("Jump over bastion.example.com to 10.0.0.5 user root password: abc12");
        none("old 192.0.2.1 new 192.0.2.2 password: abc12");
        none("192.0.2.1 password: ********");
        none("192.0.2.1 password: <ask me>");
        none("192.0.2.1\npassword: old1\npassword: new2");
        none("192.0.2.1\npassword: ١٢٣٤");
        none("192.0.2.1 password:");
        none("الباسورد: Hello123\u{200f} للسيرفر 192.0.2.71 المستخدم root");
    }

    #[test]
    fn an_email_address_is_no_server() {
        let login = "From: bob@provider.com\nIP: 192.0.2.5\nUser: root\nPassword: Qw3rty9";
        check(login, &[("192.0.2.5", 22, Some("root"), Some("Qw3rty9"))]);
        // These are meant as servers.
        for message in [
            "deploy@srv.example.com",
            "bob@example.org says: ssh -A deploy@srv.example.com",
            "bob@example.org says: server: deploy@srv.example.com",
        ] {
            check(message, &[("srv.example.com", 22, Some("deploy"), None)]);
        }
    }

    #[test]
    fn a_name_keeps_its_capitals() {
        check(
            "ssh Deploy@192.0.2.1",
            &[("192.0.2.1", 22, Some("Deploy"), None)],
        );
        check(
            "ssh://Deploy@192.0.2.1:2222",
            &[("192.0.2.1", 2222, Some("Deploy"), None)],
        );
    }

    #[test]
    fn a_password_never_goes_to_the_neighbour() {
        let blocks = "IP: 192.0.2.1\nPassword: one\n\nIP: 192.0.2.2\nPassword: two";
        check(
            blocks,
            &[
                ("192.0.2.1", 22, None, Some("one")),
                ("192.0.2.2", 22, None, Some("two")),
            ],
        );
        // Written above its server, so it would go to the wrong one.
        let above = "Password: one\nIP: 192.0.2.1\nPassword: two\nIP: 192.0.2.2";
        check(
            above,
            &[("192.0.2.1", 22, None, None), ("192.0.2.2", 22, None, None)],
        );
    }

    #[test]
    fn takes_only_what_is_clearly_a_server() {
        for message in [
            "",
            "hello",
            "see https://panel.example.com/login",
            "Abc@1234",
            "notes.txt and id.pem",
            "at 14:22",
            "version 1.2.3",
            "раypal.com",
            "192.0.2",
            "host: \u{1b}[31m",
        ] {
            assert!(read_message(message).is_empty(), "{message:?}");
        }
    }

    #[test]
    fn a_huge_message_is_read_quickly_and_nothing_leaks_in_debug() {
        let start = std::time::Instant::now();
        for piece in [
            "password",
            "192.0.2.1 ",
            "[",
            "a.b.",
            "user:",
            "\n192.0.2.1",
            "كلمة المرور",
        ] {
            let _ = read_message(&piece.repeat(100_000));
        }
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
        let found = read_message("192.0.2.1 password: hunter2");
        assert!(found[0].password.is_some());
        assert!(!format!("{found:?}").contains("hunter2"));
    }
}
