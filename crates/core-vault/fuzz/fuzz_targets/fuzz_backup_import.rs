#![no_main]

use libfuzzer_sys::fuzz_target;
use secrecy::SecretString;

fuzz_target!(|data: &[u8]| {
    let pass = SecretString::from("fuzz-passphrase".to_owned());
    let _ = core_vault::backup::import_encrypted(data, &pass);
});
