#![no_main]

use core_vault::{RecoveryKey, VaultHeader};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = serde_json::from_slice::<VaultHeader>(data);
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = RecoveryKey::from_crockford(s);
    }
});
