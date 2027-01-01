use std::path::{Path, PathBuf};

fn main() {
    update_key();
    tauri_build::build();
}

/// The maintainers' public key, if they have made one. Without it, this Acorn can't update itself.
/// See docs/release-signing.md.
fn update_key() {
    let folder = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let file = folder.join("update.pub");
    let key = match std::fs::read_to_string(&file) {
        Ok(text) => {
            println!("cargo:rerun-if-changed=update.pub");
            // Better no build than an app that can never be updated.
            if let Err(e) = minisign_verify::PublicKey::decode(&text) {
                panic!("update.pub is not a public key of minisign: {e}");
            }
            format!("Some({text:?})")
        }
        // Cargo would build everything again each time, if told to watch a file that isn't there.
        // The test `this_build_has_the_key` notices a key that came later.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "None".to_owned(),
        Err(e) => panic!("update.pub can't be read: {e}"),
    };
    let out = std::env::var_os("OUT_DIR").unwrap_or_default();
    let code = format!("const KEY: Option<&str> = {key};\n");
    if let Err(e) = std::fs::write(Path::new(&out).join("update_key.rs"), code) {
        panic!("can't write the update key: {e}");
    }
}
