//! Extensions: small files that list things on a server and offer actions on them.
//!
//! An extension holds shell commands and nothing else, so everything it can do is there
//! to read before it is added. Values that come back from a server (a container name, a
//! service) are untrusted: they only enter a command through [`render_command`], which
//! always quotes them. Templates where quoting would not hold are refused up front.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Of a view.
pub const MAX_COLUMNS: usize = 8;

pub const EXTENSION_FORMAT: &str = "acorn-extension/1";
/// Largest extension file that is accepted.
pub const MAX_EXTENSION_BYTES: usize = 64 * 1024;

const MAX_ROWS: usize = 2000;
const MAX_COMMAND_LEN: usize = 4096;
const MAX_VALUE_LEN: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtensionError {
    #[error("this isn't an Acorn extension: {0}")]
    Format(String),
    #[error("{at}: {problem}")]
    Invalid { at: String, problem: &'static str },
    #[error("{name:?} can't be used in a command: {problem}")]
    Value { name: String, problem: &'static str },
}

/// Where an action runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunIn {
    /// Out of sight, on its own channel. The result is reported when it ends.
    #[default]
    Background,
    /// Typed into the user's terminal, for anything interactive.
    Terminal,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionAction {
    pub title: String,
    /// May contain `{{column}}` in a view, never elsewhere.
    pub command: String,
    #[serde(default)]
    pub run: RunIn,
    /// Ask before running. Set it on anything that changes the server.
    #[serde(default)]
    pub confirm: bool,
    /// Asked for before the command runs. Used like columns, and quoted like them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<ExtensionInput>,
}

/// Something the user types for one action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionInput {
    /// The placeholder it fills.
    pub name: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub default: String,
}

/// Colours a row by the start of one column's text, whatever its case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionStatus {
    pub column: String,
    #[serde(default)]
    pub good: Vec<String>,
    #[serde(default)]
    pub warn: Vec<String>,
    #[serde(default)]
    pub bad: Vec<String>,
}

/// One list (or a block of text, when there are no columns).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionView {
    pub title: String,
    /// Prints one item per line, with its columns separated by tabs.
    pub command: String,
    #[serde(default)]
    pub columns: Vec<String>,
    /// For a command that prints JSON: where each column is found in an item, such as
    /// `metadata.name`. As many as there are columns, in the same order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub json: Vec<String>,
    #[serde(default)]
    pub actions: Vec<ExtensionAction>,
    /// Run the command again every so many seconds while the list is on screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ExtensionStatus>,
    /// A column of percentages, drawn as a bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meter: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Extension {
    pub format: String,
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    #[serde(default)]
    pub views: Vec<ExtensionView>,
    /// Actions that don't belong to an item in a list.
    #[serde(default)]
    pub actions: Vec<ExtensionAction>,
}

impl Extension {
    /// Read and check an untrusted extension file.
    ///
    /// # Errors
    /// Says what is wrong and where, in words an extension's author can act on.
    pub fn parse(text: &str) -> Result<Self, ExtensionError> {
        if text.len() > MAX_EXTENSION_BYTES {
            return Err(ExtensionError::Format("the file is too large".into()));
        }
        let ext: Self =
            serde_json::from_str(text).map_err(|e| ExtensionError::Format(e.to_string()))?;
        ext.validate()?;
        Ok(ext)
    }

    /// # Errors
    /// The first rule the extension breaks.
    pub fn validate(&self) -> Result<(), ExtensionError> {
        if self.format != EXTENSION_FORMAT {
            return Err(ExtensionError::Format(format!(
                "\"format\" has to be \"{EXTENSION_FORMAT}\""
            )));
        }
        let id_ok = !self.id.is_empty()
            && self.id.len() <= 64
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !id_ok {
            return Err(invalid("id", "use lowercase letters, digits and dashes"));
        }
        check_text("name", &self.name, 40)?;
        check_text("author", &self.author, 40)?;
        check_text("description", &self.description, 200)?;
        if self.views.is_empty() && self.actions.is_empty() {
            return Err(invalid("views", "add at least one view or action"));
        }
        if self.views.len() > 12 {
            return Err(invalid("views", "there can be 12 at most"));
        }
        for v in &self.views {
            check_text("view title", &v.title, 40)?;
            check_template(&v.title, &v.command, &[])?;
            check_columns(v)?;
            check_display(v)?;
            check_actions(&v.actions, &v.columns)?;
        }
        check_actions(&self.actions, &[])
    }
}

fn invalid(at: &str, problem: &'static str) -> ExtensionError {
    ExtensionError::Invalid {
        at: at.to_owned(),
        problem,
    }
}

/// Characters that are invisible or reorder text, so a command could look like another one.
fn is_deceptive(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
            | '\u{e0000}'..='\u{e007f}')
}

fn check_text(at: &str, s: &str, max: usize) -> Result<(), ExtensionError> {
    if s.trim().is_empty() {
        return Err(invalid(at, "this can't be empty"));
    }
    if s.chars().count() > max {
        return Err(invalid(at, "this is too long"));
    }
    if s.chars().any(is_deceptive) {
        return Err(invalid(at, "this contains invisible characters"));
    }
    Ok(())
}

fn is_name(s: &str) -> bool {
    s.len() <= 32
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn check_columns(view: &ExtensionView) -> Result<(), ExtensionError> {
    if view.columns.len() > MAX_COLUMNS {
        return Err(invalid(&view.title, "there can be 8 columns at most"));
    }
    for (i, c) in view.columns.iter().enumerate() {
        if !is_name(c) {
            return Err(invalid(
                &view.title,
                "column names use lowercase letters, digits and _",
            ));
        }
        if view.columns[..i].contains(c) {
            return Err(invalid(&view.title, "two columns have the same name"));
        }
    }
    if !view.json.is_empty() && view.json.len() != view.columns.len() {
        return Err(invalid(
            &view.title,
            "\"json\" needs one path for every column",
        ));
    }
    for path in &view.json {
        if path.len() > 200 || path.split('.').any(str::is_empty) {
            return Err(invalid(
                &view.title,
                "a \"json\" path is made of names with dots between them",
            ));
        }
    }
    Ok(())
}

fn check_display(view: &ExtensionView) -> Result<(), ExtensionError> {
    let at = &view.title;
    if view.refresh.is_some_and(|s| !(5..=3600).contains(&s)) {
        return Err(invalid(at, "\"refresh\" has to be 5 to 3600 seconds"));
    }
    if view
        .meter
        .as_ref()
        .is_some_and(|c| !view.columns.contains(c))
    {
        return Err(invalid(at, "\"meter\" has to be one of the columns"));
    }
    if let Some(s) = &view.status {
        if !view.columns.contains(&s.column) {
            return Err(invalid(at, "\"status\" has to use one of the columns"));
        }
        let words = || s.good.iter().chain(&s.warn).chain(&s.bad);
        if words().count() > 30 {
            return Err(invalid(at, "\"status\" can have 30 words at most"));
        }
        for w in words() {
            check_text("status word", w, 40)?;
        }
    }
    Ok(())
}

fn check_inputs(action: &ExtensionAction, columns: &[String]) -> Result<(), ExtensionError> {
    let at = &action.title;
    if action.inputs.len() > 4 {
        return Err(invalid(at, "there can be 4 inputs at most"));
    }
    for (i, input) in action.inputs.iter().enumerate() {
        if !is_name(&input.name) {
            return Err(invalid(
                at,
                "input names use lowercase letters, digits and _",
            ));
        }
        if columns.contains(&input.name) || action.inputs[..i].iter().any(|o| o.name == input.name)
        {
            return Err(invalid(
                at,
                "an input has the name of a column or another input",
            ));
        }
        check_text("input label", &input.label, 40)?;
        if !input.default.is_empty() {
            check_text("input default", &input.default, 200)?;
        }
    }
    Ok(())
}

fn check_actions(actions: &[ExtensionAction], columns: &[String]) -> Result<(), ExtensionError> {
    if actions.len() > 12 {
        return Err(invalid("actions", "there can be 12 at most"));
    }
    for a in actions {
        check_text("action title", &a.title, 40)?;
        check_inputs(a, columns)?;
        let mut names = columns.to_vec();
        names.extend(a.inputs.iter().map(|i| i.name.clone()));
        check_template(&a.title, &a.command, &names)?;
    }
    Ok(())
}

enum Piece<'a> {
    Text(&'a str),
    Slot { name: &'a str, starts_word: bool },
}

fn check_template(at: &str, command: &str, columns: &[String]) -> Result<(), ExtensionError> {
    for piece in split_template(at, command)? {
        if let Piece::Slot { name, .. } = piece
            && !columns.iter().any(|c| c == name)
        {
            return Err(invalid(
                at,
                "a {{placeholder}} doesn't match any column or input",
            ));
        }
    }
    Ok(())
}

/// Split a command at its placeholders, refusing any place where a single-quoted value
/// could be read as something other than one plain word.
fn split_template<'a>(at: &str, command: &'a str) -> Result<Vec<Piece<'a>>, ExtensionError> {
    if command.trim().is_empty() {
        return Err(invalid(at, "the command is empty"));
    }
    if command.len() > MAX_COMMAND_LEN {
        return Err(invalid(at, "the command is too long"));
    }
    if command.chars().any(is_deceptive) {
        return Err(invalid(
            at,
            "the command contains invisible characters or a line break",
        ));
    }
    let bytes = command.as_bytes();
    let mut pieces = Vec::new();
    let mut quote: Option<u8> = None;
    // Quotes begin anew inside `"$(…)"`, so where a value stands can't be told from here.
    let mut nested = false;
    let (mut i, mut text_from) = (0, 0);
    while i < bytes.len() {
        if let Some(name) = slot_at(command, i) {
            if quote.is_some() {
                return Err(invalid(
                    at,
                    "a {{placeholder}} is inside quotes; Acorn adds the quotes itself",
                ));
            }
            let before = command[..i].trim_end();
            if before.is_empty() || before.ends_with(['|', ';', '&', '(']) {
                return Err(invalid(at, "a {{placeholder}} can't be the command itself"));
            }
            if matches!(bytes[i - 1], b'\\' | b'$') {
                return Err(invalid(at, "a {{placeholder}} can't follow \\ or $"));
            }
            pieces.push(Piece::Text(&command[text_from..i]));
            pieces.push(Piece::Slot {
                name,
                starts_word: bytes[i - 1].is_ascii_whitespace(),
            });
            i += name.len() + 4;
            text_from = i;
            continue;
        }
        match (quote, bytes[i]) {
            // Nothing is special inside single quotes, not even a backslash.
            (Some(b'\''), b'\'') => quote = None,
            (Some(b'\''), _) => {}
            // A backslash escapes the next byte, unless a placeholder starts there.
            (_, b'\\') if slot_at(command, i + 1).is_none() => i += 1,
            (Some(b'"'), b'`') => nested = true,
            (Some(b'"'), b'$') if begins_anew(&command[i + 1..]) => nested = true,
            (Some(q), b) if q == b => quote = None,
            // In `$'...'` bash gives the backslash a meaning, so it ends somewhere else.
            (None, b'\'') if i > 0 && bytes[i - 1] == b'$' => {
                return Err(invalid(at, "$'...' quotes can't be used; write '...'"));
            }
            (None, b @ (b'\'' | b'"' | b'`')) => quote = Some(b),
            _ => {}
        }
        i += 1;
    }
    if quote.is_some() {
        return Err(invalid(at, "a quote is never closed"));
    }
    if nested && !pieces.is_empty() {
        return Err(invalid(
            at,
            "a command with a {{placeholder}} can't have $(...), `...` or ${...:...} inside double quotes",
        ));
    }
    pieces.push(Piece::Text(&command[text_from..]));
    Ok(pieces)
}

/// Whether what follows a `$` holds a command or words of its own. A plain `${NAME}` doesn't.
fn begins_anew(rest: &str) -> bool {
    if rest.starts_with('(') {
        return true;
    }
    rest.strip_prefix('{').is_some_and(|inner| {
        let name = inner.split('}').next().unwrap_or_default();
        !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    })
}

/// The name in `{{name}}` at `i`. Go templates such as `{{.Names}}` are not placeholders.
fn slot_at(command: &str, i: usize) -> Option<&str> {
    let rest = command.as_bytes().get(i..)?.strip_prefix(b"{{")?;
    let end = rest.windows(2).position(|w| w == b"}}")?;
    std::str::from_utf8(&rest[..end])
        .ok()
        .filter(|n| is_name(n))
}

/// Fill a command's placeholders. Every value becomes exactly one shell word.
///
/// # Errors
/// Refuses templates [`Extension::validate`] would refuse, missing or empty values, and
/// values that could be read as an option, end a line or be escaped differently by
/// another shell.
pub fn render_command(
    command: &str,
    values: &BTreeMap<String, String>,
) -> Result<String, ExtensionError> {
    let mut out = String::with_capacity(command.len());
    for piece in split_template("command", command)? {
        match piece {
            Piece::Text(t) => out.push_str(t),
            Piece::Slot { name, starts_word } => {
                let fail = |problem| ExtensionError::Value {
                    name: name.to_owned(),
                    problem,
                };
                let v = values.get(name).ok_or_else(|| fail("it has no value"))?;
                if v.is_empty() {
                    return Err(fail("it is empty"));
                }
                if v.len() > MAX_VALUE_LEN {
                    return Err(fail("it is too long"));
                }
                if v.chars().any(is_deceptive) {
                    return Err(fail("it contains invisible characters"));
                }
                // fish treats a backslash inside single quotes as an escape.
                if v.contains('\\') {
                    return Err(fail("it contains a backslash"));
                }
                if starts_word && v.starts_with('-') {
                    return Err(fail("it starts with a dash, like an option"));
                }
                out.push('\'');
                out.push_str(&v.replace('\'', r"'\''"));
                out.push('\'');
            }
        }
    }
    Ok(out)
}

/// Read a view's output: one item per line, `columns` tab-separated cells. Short lines are
/// padded; extra cells stay with the last column.
#[must_use]
pub fn parse_rows(output: &str, columns: usize) -> Vec<Vec<String>> {
    output
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(MAX_ROWS)
        .map(|l| {
            let mut cells: Vec<String> = l
                .splitn(columns.max(1), '\t')
                .map(|c| c.trim().to_owned())
                .collect();
            cells.resize(columns.max(1), String::new());
            cells
        })
        .collect()
}

/// Items of a command that prints JSON: a list, an object with a list called `items` (as
/// kubectl prints), one object per line (as docker prints), or a single object.
///
/// # Errors
/// A sentence for the user if the output isn't JSON.
pub fn parse_json_rows(output: &str, paths: &[String]) -> Result<Vec<Vec<String>>, String> {
    let mut items = Vec::new();
    for value in serde_json::Deserializer::from_str(output).into_iter::<Value>() {
        match value.map_err(|_| "the command didn't print JSON".to_owned())? {
            Value::Array(list) => items.extend(list),
            Value::Object(mut o) if o.get("items").is_some_and(Value::is_array) => {
                if let Some(Value::Array(list)) = o.remove("items") {
                    items.extend(list);
                }
            }
            other => items.push(other),
        }
        if items.len() >= MAX_ROWS {
            break;
        }
    }
    Ok(items
        .iter()
        .take(MAX_ROWS)
        .map(|item| paths.iter().map(|p| cell(find(item, p))).collect())
        .collect())
}

/// Follow `a.b.0`. A number is a place in a list.
fn find<'a>(item: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(item, |at, part| match at {
        Value::Array(list) => list.get(part.parse::<usize>().ok()?),
        other => other.get(part),
    })
}

fn cell(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Array(list)) => {
            let cells: Vec<String> = list.iter().map(|v| cell(Some(v))).collect();
            cells.join(", ")
        }
        Some(other) => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn with(views: &str) -> String {
        format!(
            r#"{{"format":"acorn-extension/1","id":"docker","name":"Docker","author":"Me","description":"Containers","views":{views}}}"#
        )
    }
    fn action(command: &str) -> String {
        with(&format!(
            r#"[{{"title":"List","command":"ls","columns":["name"],"actions":[{{"title":"Go","command":{}}}]}}]"#,
            serde_json::to_string(command).unwrap()
        ))
    }
    /// bash reads a backslash inside `$'...'` as an escape, so the quote ends later than it seems.
    #[test]
    fn a_placeholder_cannot_hide_in_ansi_quotes() {
        let values = BTreeMap::from([("x".to_owned(), "$(id)".to_owned())]);
        assert!(render_command(r"echo $'a\' {{x}}", &values).is_err());
        assert!(render_command(r"grep 'a$' {{x}}", &values).is_ok());
    }

    #[test]
    fn json_output_fills_the_columns() {
        let paths = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let kubectl = r#"{"kind":"List","items":[
            {"metadata":{"name":"web"},"status":{"phase":"Running"},"spec":{"ports":[80,443]}},
            {"metadata":{"name":"db"}}]}"#;
        assert_eq!(
            parse_json_rows(
                kubectl,
                &paths(&[
                    "metadata.name",
                    "status.phase",
                    "spec.ports",
                    "spec.ports.1"
                ])
            )
            .unwrap(),
            [["web", "Running", "80, 443", "443"], ["db", "", "", ""]]
        );
        let docker = "{\"Names\":\"a\",\"Up\":true}\n{\"Names\":\"b\",\"Up\":null}\n";
        assert_eq!(
            parse_json_rows(docker, &paths(&["Names", "Up"])).unwrap(),
            [["a", "true"], ["b", ""]]
        );
        assert_eq!(parse_json_rows("[]", &paths(&["a"])).unwrap().len(), 0);
        assert_eq!(parse_json_rows("", &paths(&["a"])).unwrap().len(), 0);
        assert!(parse_json_rows("NAME READY", &paths(&["a"])).is_err());

        let view = |json: &str| {
            with(&format!(
                r#"[{{"title":"L","command":"x","columns":["a","b"],"json":{json}}}]"#
            ))
        };
        assert!(Extension::parse(&view(r#"["x.y","z"]"#)).is_ok());
        for bad in [r#"["x"]"#, r#"["x","y..z"]"#, r#"["x",""]"#] {
            assert!(Extension::parse(&view(bad)).is_err(), "{bad}");
        }
    }

    fn values(v: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("name".to_owned(), v.to_owned())])
    }

    #[test]
    fn reads_an_extension_and_leaves_go_templates_alone() {
        let ext = Extension::parse(&with(
            r#"[{"title":"Containers","command":"docker ps --format '{{.Names}}\\t{{.Status}}'","columns":["name","status"],
                "actions":[{"title":"Shell","command":"docker exec -it {{name}} sh","run":"terminal"}]}]"#,
        ))
        .unwrap();
        assert_eq!(ext.views[0].actions[0].run, RunIn::Terminal);
        assert!(!ext.views[0].actions[0].confirm);
    }

    #[test]
    fn refuses_templates_where_quoting_would_not_hold() {
        for bad in [
            "echo '{{name}}'",
            "echo \"{{name}}\"",
            "echo `ls {{name}}`",
            "sh -c 'docker logs {{name}}'",
            "echo \"$(cat {{name}})\"",
            "echo \\{{name}}",
            "echo \\\\\\{{name}}",
            "echo ${{name}}",
            "{{name}} --help",
            "true && {{name}}",
            "echo {{other}}",
            "echo 'open",
            "echo {{name}}\nrm x",
            "echo \u{202e}{{name}}",
            "",
        ] {
            assert!(Extension::parse(&action(bad)).is_err(), "{bad:?}");
        }
        for good in ["echo {{name}}", "a 'b' {{name}} \"c\"", "x --n={{name}}"] {
            Extension::parse(&action(good)).unwrap();
        }
    }

    #[test]
    fn says_what_is_wrong() {
        let typo = with(r#"[{"title":"A","cmd":"ls"}]"#);
        let e = Extension::parse(&typo).unwrap_err();
        assert!(e.to_string().contains("cmd"), "{e}");
        let e = Extension::parse(&action("echo '{{name}}'")).unwrap_err();
        assert!(e.to_string().starts_with("Go: "), "{e}");
    }

    #[test]
    fn checks_what_a_list_shows_and_asks() {
        let view = |rest: &str| {
            Extension::parse(&with(&format!(
                r#"[{{"title":"A","command":"ls","columns":["name","used"],{rest}}}]"#
            )))
        };
        let ok = view(
            r#""refresh":5,"meter":"used","status":{"column":"name","good":["Up"]},
               "actions":[{"title":"Scale","command":"scale {{name}} {{count}}",
                           "inputs":[{"name":"count","label":"How many","default":"2"}]}]"#,
        )
        .unwrap();
        // What the app stores has to be readable again.
        let text = serde_json::to_string(&ok).unwrap();
        assert_eq!(Extension::parse(&text).unwrap(), ok);
        for bad in [
            r#""refresh":1"#,
            r#""refresh":9999"#,
            r#""meter":"size""#,
            r#""status":{"column":"size"}"#,
            r#""status":{"column":"name","good":[""]}"#,
            r#""actions":[{"title":"A","command":"a {{x}}","inputs":[{"name":"name","label":"L"}]}]"#,
            r#""actions":[{"title":"A","command":"a {{x}}","inputs":[{"name":"X","label":"L"}]}]"#,
            r#""actions":[{"title":"A","command":"a '{{x}}'","inputs":[{"name":"x","label":"L"}]}]"#,
        ] {
            assert!(view(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_hostile_value_stays_one_word() {
        let run = |v: &str| render_command("echo {{name}}", &values(v));
        assert_eq!(
            run("web'; rm -rf ~ #").unwrap(),
            r"echo 'web'\''; rm -rf ~ #'"
        );
        for bad in ["", "-rf", "a\nb", "a\\b", "a\u{1b}[0m", "\u{202e}x"] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            render_command("x --n={{name}}", &values("-5")).unwrap(),
            "x --n='-5'"
        );
        assert!(render_command("echo {{name}}", &BTreeMap::new()).is_err());
    }

    #[test]
    fn rows_are_padded_and_blank_lines_dropped() {
        assert_eq!(
            parse_rows("web\tUp 2 days\n\ndb\n", 2),
            [vec!["web", "Up 2 days"], vec!["db", ""]]
        );
        assert_eq!(parse_rows("a\tb\tc", 2), [vec!["a", "b\tc"]]);
    }

    proptest! {
        /// The real shell must see exactly the value, whatever is in it.
        #[test]
        #[cfg(unix)]
        fn sh_agrees_with_the_quoting(v in "[ -~é]{1,40}") {
            if let Ok(cmd) = render_command("printf %s {{name}}", &values(&v)) {
                let out = std::process::Command::new("sh").arg("-c").arg(&cmd).output().unwrap();
                prop_assert_eq!(String::from_utf8(out.stdout).unwrap(), v);
            }
        }

        #[test]
        fn never_panics(s in "\\PC{0,80}") {
            let _ = render_command(&s, &values("x"));
            let _ = Extension::parse(&action(&s));
        }
    }
}
