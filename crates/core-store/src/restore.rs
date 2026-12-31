//! Putting the items of a backup back.

use core_domain::{ItemMeta, ItemPayload, Label};
use core_vault::UnlockedVault;
use zeroize::Zeroizing;

use crate::repo::{read_stored, write_stored};
use crate::{StoreError, VaultStore};

/// What happened to the items of a backup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RestoreReport {
    /// Missing, deleted or older here: now as in the backup.
    pub restored: usize,
    /// The same here.
    pub unchanged: usize,
    /// Changed here after the backup. That stays, and the backup's version is next to it as
    /// "… (from backup)". Trusted host keys can't be renamed and just stay.
    pub newer_here: usize,
}

impl VaultStore {
    /// Put the items of a backup into `vault`, all or none. Counts as an edit, so it reaches other
    /// devices like one and a sync doesn't undo it. Never overwrites something newer.
    ///
    /// # Errors
    /// Returns [`StoreError`] if an item can't be encrypted or stored.
    pub fn restore_items(
        &self,
        vault: &UnlockedVault,
        items: &[(ItemMeta, ItemPayload)],
    ) -> Result<RestoreReport, StoreError> {
        let vault_id = vault.vault_id();
        let mut report = RestoreReport::default();
        let tx = self.exclusive()?;
        let present = self.list_items(vault)?;
        for (meta, payload) in items {
            let mut meta = ItemMeta { vault_id, ..*meta };
            if let Some((here, sealed)) = read_stored(&tx, vault_id, meta.id)? {
                if let Some(sealed) = &sealed {
                    if same_content(&vault.open(&here, sealed)?, payload)? {
                        report.unchanged += 1;
                        continue;
                    }
                    if here.updated_at >= meta.updated_at {
                        report.newer_here += 1;
                        let Some(copy) = relabelled(payload.clone(), "from backup") else {
                            continue;
                        };
                        if contains(&present, &copy)? {
                            continue; // the same backup, restored again
                        }
                        let beside = ItemMeta::new(vault_id, meta.kind);
                        let sealed = vault.seal(&beside, &copy)?;
                        write_stored(&tx, vault_id, &(beside, Some(sealed)))?;
                        continue;
                    }
                }
                meta = ItemMeta {
                    created_at: meta.created_at,
                    deleted: false,
                    ..here.bumped()
                };
            }
            let sealed = vault.seal(&meta, payload)?;
            write_stored(&tx, vault_id, &(meta, Some(sealed)))?;
            report.restored += 1;
        }
        tx.commit()?;
        Ok(report)
    }
}

/// Whether two items hold the same. What is decrypted for this is wiped afterwards.
///
/// # Errors
/// Returns [`StoreError::Domain`] if an item can't be written as JSON.
pub fn same_content(a: &ItemPayload, b: &ItemPayload) -> Result<bool, StoreError> {
    let (a_json, b_json) = (Zeroizing::new(a.to_json()?), Zeroizing::new(b.to_json()?));
    Ok(a.kind() == b.kind() && *a_json == *b_json)
}

/// Whether one of `items` has exactly this content.
fn contains(items: &[(ItemMeta, ItemPayload)], payload: &ItemPayload) -> Result<bool, StoreError> {
    for (_, item) in items {
        if item.kind() == payload.kind() && same_content(item, payload)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The same content under a name that says where it came from, "name (`why`)". Trusted host keys
/// have no name.
#[must_use]
pub fn relabelled(mut payload: ItemPayload, why: &str) -> Option<ItemPayload> {
    let label = match &mut payload {
        ItemPayload::Host(v) => &mut v.label,
        ItemPayload::Credential(v) => &mut v.label,
        ItemPayload::Group(v) => &mut v.label,
        ItemPayload::Snippet(v) => &mut v.label,
        ItemPayload::Tunnel(v) => &mut v.label,
        ItemPayload::KnownHost(_) => return None,
    };
    if let Ok(renamed) = Label::new(format!("{} ({why})", label.as_str())) {
        *label = renamed;
    }
    Some(payload)
}
