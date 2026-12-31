//! Which fonts are installed, for the font lists in Appearance.

use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemFont {
    family: String,
    monospace: bool,
}

/// One entry per family, sorted. A family counts as monospaced if any of its faces is.
fn families(db: &fontdb::Database) -> Vec<SystemFont> {
    let mut found: BTreeMap<String, bool> = BTreeMap::new();
    for face in db.faces() {
        // The first name is the English one. Names starting with a dot are private to macOS.
        let Some((name, _)) = face.families.first() else {
            continue;
        };
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        // Many Nerd Fonts don't say that they are monospaced. All are, except the "Propo" ones.
        let nerd = name.contains("Nerd Font") && !name.contains("Propo");
        let mono = face.monospaced || nerd || name.contains(" Mono");
        *found.entry(name.clone()).or_default() |= mono;
    }
    found
        .into_iter()
        .map(|(family, monospace)| SystemFont { family, monospace })
        .collect()
}

/// Reads the headers of every font file, so not on the main thread. Nothing is kept.
#[tauri::command(async)]
pub fn fonts_list() -> Vec<SystemFont> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    families(&db)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(name: &str, monospaced: bool) -> fontdb::FaceInfo {
        fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source: fontdb::Source::Binary(std::sync::Arc::new([0u8; 0])),
            index: 0,
            families: vec![(name.into(), fontdb::Language::English_UnitedStates)],
            post_script_name: name.into(),
            style: fontdb::Style::Normal,
            weight: fontdb::Weight::NORMAL,
            stretch: fontdb::Stretch::Normal,
            monospaced,
        }
    }

    #[test]
    fn lists_each_family_once_and_knows_nerd_fonts() {
        let mut db = fontdb::Database::new();
        for (name, mono) in [
            ("Hack", true),
            ("Hack", false),
            ("Meslo Nerd Font", false),
            ("Meslo Nerd Font Propo", false),
            ("Noto Sans", false),
            (".SF NS", false),
        ] {
            db.push_face_info(face(name, mono));
        }
        let found = families(&db);
        let names: Vec<_> = found
            .iter()
            .map(|f| (f.family.as_str(), f.monospace))
            .collect();
        assert_eq!(
            names,
            [
                ("Hack", true),
                ("Meslo Nerd Font", true),
                ("Meslo Nerd Font Propo", false),
                ("Noto Sans", false)
            ]
        );
    }
}
