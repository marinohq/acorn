use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroize;

/// What a newer Acorn saved in an item and this one doesn't know. It is kept and written back.
/// Otherwise an older Acorn that renames a host would drop it, and sync would carry the loss to
/// every computer.
///
/// Only fields of the item itself are kept, so a new field never goes inside a nested value, such
/// as the secret of a credential.
///
/// An older Acorn also keeps them when it replaces the secret beside them. So a new field that says
/// something about the secret, such as when it ends, has to name the secret by its fingerprint.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Newer(BTreeMap<String, Value>);

/// Never the content: a field of a credential can be a secret.
impl fmt::Debug for Newer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Newer({} fields)", self.0.len())
    }
}

impl Drop for Newer {
    fn drop(&mut self) {
        self.0.values_mut().for_each(wipe);
    }
}

fn wipe(value: &mut Value) {
    match value {
        Value::String(s) => s.zeroize(),
        Value::Array(all) => all.iter_mut().for_each(wipe),
        Value::Object(all) => all.values_mut().for_each(wipe),
        _ => {}
    }
}
