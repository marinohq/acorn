//! The cases other programs test against have to describe what this one does.

use std::collections::BTreeMap;

use core_domain::{Extension, render_command};
use serde::Deserialize;

#[derive(Deserialize)]
struct Cases {
    valid: Vec<Case>,
    invalid: Vec<Case>,
    commands: Vec<Command>,
}
#[derive(Deserialize)]
struct Case {
    name: String,
    extension: serde_json::Value,
}
#[derive(Deserialize)]
struct Command {
    command: String,
    values: BTreeMap<String, String>,
    result: Option<String>,
}

#[test]
fn the_shared_cases_hold() {
    let text = include_str!("../../../community/extension-format/cases.json");
    let cases: Cases = serde_json::from_str(text).unwrap();
    for c in cases.valid {
        Extension::parse(&c.extension.to_string()).unwrap_or_else(|e| panic!("{}: {e}", c.name));
    }
    for c in cases.invalid {
        assert!(
            Extension::parse(&c.extension.to_string()).is_err(),
            "{} should be refused",
            c.name
        );
    }
    for c in cases.commands {
        assert_eq!(
            render_command(&c.command, &c.values).ok(),
            c.result,
            "{} with {:?}",
            c.command,
            c.values
        );
    }
}
