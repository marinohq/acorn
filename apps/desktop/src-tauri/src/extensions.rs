//! Running what extensions describe. The commands come from files the user reviewed; the
//! values filled into them come from servers and are quoted in `core-domain`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use core_domain::{Extension, MAX_COLUMNS, parse_json_rows, parse_rows, render_command};
use serde::Serialize;
use tauri::State;

use crate::AppState;

const MAX_OUTPUT: usize = 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// Read one extension file. Rejects anything the core doesn't allow.
#[tauri::command]
pub(crate) fn extension_read(text: String) -> Result<Extension, String> {
    Extension::parse(&text).map_err(|e| e.to_string())
}

/// The exact command that would run, for confirming it or typing it into a terminal.
#[tauri::command]
pub(crate) fn extension_command(
    command: String,
    values: BTreeMap<String, String>,
) -> Result<String, String> {
    render_command(&command, &values).map_err(|e| e.to_string())
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExtensionOutputDto {
    rows: Vec<Vec<String>>,
    text: String,
    /// What went wrong, if anything did.
    error: Option<String>,
}

#[tauri::command]
pub(crate) async fn extension_run(
    state: State<'_, AppState>,
    session_id: String,
    command: String,
    values: BTreeMap<String, String>,
    columns: usize,
    json: Option<Vec<String>>,
) -> Result<ExtensionOutputDto, String> {
    // The page checked the file already, but what it sends is only what it says.
    if columns > MAX_COLUMNS || json.as_ref().is_some_and(|j| j.len() > MAX_COLUMNS) {
        return Err("too many columns".to_owned());
    }
    let command = render_command(&command, &values).map_err(|e| e.to_string())?;
    let session = {
        let sessions = state.sessions.lock().await;
        let handle = sessions
            .get(&session_id)
            .ok_or_else(|| "that session is closed".to_owned())?;
        Arc::clone(&handle.session)
    };
    let out = session
        .exec_bounded(&command, MAX_OUTPUT, TIME_LIMIT)
        .await
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut result = output(
        &stdout,
        &String::from_utf8_lossy(&out.stderr),
        out.exit_status,
        columns,
    );
    if let Some(paths) = json.filter(|p| !p.is_empty()) {
        result.rows = Vec::new();
        // A command that failed says why itself.
        if result.error.is_none() {
            match parse_json_rows(&stdout, &paths) {
                Ok(rows) => result.rows = rows,
                Err(why) => result.error = Some(why),
            }
        }
    }
    Ok(result)
}

/// A pipe hides the failure of its first command (`docker ps | awk …` succeeds without
/// Docker), so error text with nothing to show counts as a failure too.
fn output(stdout: &str, stderr: &str, status: Option<u32>, columns: usize) -> ExtensionOutputDto {
    let failed = status.is_none_or(|s| s != 0);
    let stderr = stderr.trim();
    let empty = stdout.trim().is_empty();
    let error = if failed && stderr.is_empty() {
        Some(match status {
            Some(s) => format!("the command ended with status {s}"),
            None => "the command was interrupted".to_owned(),
        })
    } else if !stderr.is_empty() && (failed || empty) {
        Some(stderr.chars().take(600).collect())
    } else {
        None
    };
    ExtensionOutputDto {
        rows: if columns == 0 {
            Vec::new()
        } else {
            parse_rows(stdout, columns)
        },
        text: if columns == 0 {
            stdout.trim_end().to_owned()
        } else {
            String::new()
        },
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_hidden_by_a_pipe_is_reported() {
        let missing = output("", "sh: docker: command not found\n", Some(0), 2);
        assert_eq!(
            missing.error.as_deref(),
            Some("sh: docker: command not found")
        );
        let warned = output("web\tUp\n", "warning: old API\n", Some(0), 2);
        assert_eq!((warned.error, warned.rows.len()), (None, 1));
        assert!(output("", "", Some(3), 0).error.unwrap().contains('3'));
        assert!(output("", "", Some(0), 1).error.is_none());
        assert_eq!(output("a\nb\n", "", Some(0), 0).text, "a\nb");
    }

    /// Every extension in the repository has to load, and the bundled list has to match.
    #[test]
    fn community_extensions_are_valid_and_bundled() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../community/extensions");
        let mut found = Vec::new();
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            if name == "index" || path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let ext = Extension::parse(&std::fs::read_to_string(&path).unwrap())
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(ext.id, name, "the file name has to match the id");
            found.push(ext);
        }
        found.sort_by(|a, b| a.id.cmp(&b.id));
        #[derive(serde::Deserialize)]
        struct Index {
            extensions: Vec<Extension>,
        }
        let index = std::fs::read_to_string(format!("{dir}/index.json")).unwrap();
        let index: Index = serde_json::from_str(&index).unwrap();
        assert_eq!(index.extensions, found, "run `pnpm community`");
    }
}
