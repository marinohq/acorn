use std::io::{Error, ErrorKind, Result};
use std::process::{Command, Stdio};

use crate::Platform;

const MAX_LINK: usize = 4096;

/// Whether a link may leave Acorn. Links come from servers, so only plain web addresses do:
/// no other schemes, no control characters, and no `user@` that makes one site look like another.
#[must_use]
pub fn is_web_link(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let site = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    url.len() <= MAX_LINK
        && !site.is_empty()
        && !site.starts_with(':')
        && !site.contains('@')
        && url
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '`'))
}

/// Open a web link in the user's browser.
///
/// # Errors
/// If [`is_web_link`] says no, or the system has no way to open links.
pub fn open_web_link(url: &str) -> Result<()> {
    if !is_web_link(url) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "only plain http and https links can be opened",
        ));
    }
    let (program, first): (&str, &[&str]) = match Platform::current() {
        Platform::Windows => ("rundll32.exe", &["url.dll,FileProtocolHandler"]),
        Platform::MacOs => ("open", &[]),
        _ => ("xdg-open", &[]),
    };
    let mut child = Command::new(program)
        .args(first)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Nobody else waits for it.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Open a file in the user's text editor. Never in whatever the system would pick for its
/// kind: the file comes from a server, and that could be running it.
///
/// # Errors
/// If no text editor is known, or it doesn't start.
pub fn open_in_text_editor(file: &std::path::Path) -> Result<()> {
    let mut command = match Platform::current() {
        Platform::Windows => Command::new("notepad.exe"),
        Platform::MacOs => {
            let mut open = Command::new("open");
            open.arg("-t");
            open
        }
        _ => {
            let answer = Command::new("xdg-mime")
                .args(["query", "default", "text/plain"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()?;
            let editor = String::from_utf8_lossy(&answer.stdout);
            let editor = desktop_entry(&editor)
                .ok_or_else(|| Error::new(ErrorKind::NotFound, "no text editor is set up"))?;
            let mut launch = Command::new("gtk-launch");
            launch.arg(editor);
            launch
        }
    };
    let mut child = command
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The name of an installed application, as `xdg-mime` prints it.
fn desktop_entry(answer: &str) -> Option<&str> {
    let name = answer.trim();
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    (plain && !name.starts_with(['-', '.']) && name.ends_with(".desktop")).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::{desktop_entry, is_web_link};

    #[test]
    fn only_an_application_name_is_launched() {
        let editor = "org.gnome.TextEditor.desktop";
        assert_eq!(desktop_entry(&format!("{editor}\n")), Some(editor));
        for bad in ["", "\n", "vim", "../x.desktop", "-x.desktop", "a b.desktop"] {
            assert_eq!(desktop_entry(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_plain_web_links_leave_the_app() {
        for ok in [
            "https://example.com",
            "http://10.0.0.1:8080/a?b=c&d=%20#e",
            "https://example.com/@user",
            "http://[::1]:3000/",
        ] {
            assert!(is_web_link(ok), "{ok}");
        }
        let long = format!("https://example.com/{}", "a".repeat(5000));
        for bad in [
            "",
            "https://",
            "https:///path",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ssh://host",
            "--help",
            "https://bank.example@evil.example/",
            "https://bank.example\\@evil.example/",
            "https://example.com/a b",
            "https://example.com/\n",
            "https://example.com/\"&calc",
            "https://ex\u{202e}ample.com",
            &long,
        ] {
            assert!(!is_web_link(bad), "{bad}");
        }
    }
}
