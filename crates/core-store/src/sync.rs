//! What folder sync keeps in the database. The rules are in `core-sync`.

use std::collections::{BTreeMap, BTreeSet};

use core_domain::{ItemId, VaultId, VaultInfo};
use core_vault::VaultHeader;
use rusqlite::{Connection, OptionalExtension, params};

use crate::repo::{PATIENCE, write_header, write_stored};
use crate::{StoreError, StoredItem, VaultStore};

/// A keyed hash that stands for one version of an item.
pub type Tag = [u8; 16];

/// Which version of an item is stored here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemVersion {
    /// Hash of the stored item when this was written. If it differs now, the item was edited.
    pub content: Tag,
    pub id: Tag,
    /// The version that first had this content.
    pub origin: Tag,
    /// Every version this one replaces, directly or not.
    pub replaces: BTreeSet<Tag>,
}

/// Everything a sync needs to know about one vault.
pub struct SyncSnapshot {
    pub info: VaultInfo,
    pub header: VaultHeader,
    /// Tombstones included. No version: never synced.
    pub items: Vec<(StoredItem, Option<ItemVersion>)>,
    /// The name this device writes under.
    pub own_device: Option<Tag>,
    /// The number each device was last seen with, this one included.
    pub devices: BTreeMap<Tag, u64>,
}

/// What a sync wants to store.
#[derive(Default)]
pub struct SyncChanges {
    pub header: Option<VaultHeader>,
    pub items: Vec<StoredItem>,
    pub versions: Vec<(ItemId, ItemVersion)>,
}

impl VaultStore {
    /// Read a vault, let `decide` compute changes, and store them. Nobody can write in between,
    /// and if anything fails nothing is stored.
    ///
    /// `decide` must have checked that each item opens with this vault's key.
    ///
    /// # Errors
    /// What `decide` returns, or [`StoreError`].
    pub fn sync_transaction<T, E: From<StoreError>>(
        &self,
        vault_id: VaultId,
        decide: impl FnOnce(SyncSnapshot) -> Result<(SyncChanges, T), E>,
    ) -> Result<T, E> {
        self.settle(vault_id, None, decide)
    }

    /// [`VaultStore::sync_transaction`] for a vault that isn't here yet, in a
    /// database that has none. If anything fails, it
    /// still isn't.
    ///
    /// # Errors
    /// What `decide` returns, or [`StoreError`].
    pub fn join_transaction<T, E: From<StoreError>>(
        &self,
        info: &VaultInfo,
        header: &VaultHeader,
        decide: impl FnOnce(SyncSnapshot) -> Result<(SyncChanges, T), E>,
    ) -> Result<T, E> {
        self.settle(info.id, Some((info, header)), decide)
    }

    fn settle<T, E: From<StoreError>>(
        &self,
        vault_id: VaultId,
        new: Option<(&VaultInfo, &VaultHeader)>,
        decide: impl FnOnce(SyncSnapshot) -> Result<(SyncChanges, T), E>,
    ) -> Result<T, E> {
        let tx = self.exclusive_and_lasting()?;
        if let Some((info, header)) = new {
            // Another program may have made one since the caller looked. Only the first is opened.
            if !self.list_vaults()?.is_empty() {
                return Err(StoreError::AlreadyHasVault.into());
            }
            self.create_vault(info, header)?;
        }
        let (changes, out) = decide(self.sync_snapshot(vault_id)?)?;
        if let Some(header) = &changes.header {
            write_header(&tx, header)?;
        }
        for item in &changes.items {
            write_stored(&tx, vault_id, item)?;
        }
        for (id, version) in &changes.versions {
            write_version(&tx, *id, version)?;
        }
        tx.commit().map_err(StoreError::from)?;
        // No error from here on: all of it is stored, and `out` says what has changed.
        if changes.header.is_some() {
            self.forget_old_pages(PATIENCE);
        }
        Ok(out)
    }

    fn sync_snapshot(&self, vault_id: VaultId) -> Result<SyncSnapshot, StoreError> {
        let (info, header) = self.get_vault(vault_id)?;
        let mut items = Vec::new();
        for item in self.list_stored(vault_id)? {
            let version = read_version(&self.conn, item.0.id)?;
            items.push((item, version));
        }
        let mut own_device = None;
        let mut devices = BTreeMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT device_id, sequence, is_own FROM sync_devices WHERE vault_id = ?1")?;
        for row in stmt.query_map([vault_id.as_bytes().as_slice()], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })? {
            let (id, sequence, own) = row?;
            let id = tag(&id)?;
            let sequence =
                u64::try_from(sequence).map_err(|_| StoreError::CorruptRow("sequence range"))?;
            devices.insert(id, sequence);
            if own {
                own_device = Some(id);
            }
        }
        Ok(SyncSnapshot {
            info,
            header,
            items,
            own_device,
            devices,
        })
    }

    /// Devices that are gone for good. If one writes again, it is a new one.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite failure.
    pub fn forget_sync_devices(&self, vault_id: VaultId, gone: &[Tag]) -> Result<(), StoreError> {
        let tx = self.exclusive()?;
        for id in gone {
            tx.execute(
                "DELETE FROM sync_devices WHERE vault_id = ?1 AND device_id = ?2 AND is_own = 0",
                params![vault_id.as_bytes().as_slice(), id.as_slice()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Remember the number of each device in a folder, and the name this one writes under.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite failure.
    pub fn save_sync_devices(
        &self,
        vault_id: VaultId,
        own: Tag,
        devices: &BTreeMap<Tag, u64>,
    ) -> Result<(), StoreError> {
        let vid = vault_id.as_bytes().as_slice();
        let tx = self.exclusive()?;
        tx.execute(
            "UPDATE sync_devices SET is_own = 0 WHERE vault_id = ?1",
            [vid],
        )?;
        for (id, sequence) in devices {
            let sequence = i64::try_from(*sequence)
                .map_err(|_| StoreError::CorruptRow("sequence overflow"))?;
            tx.execute(
                "INSERT INTO sync_devices (vault_id, device_id, sequence, is_own)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(vault_id, device_id) DO UPDATE SET
                    sequence = excluded.sequence, is_own = excluded.is_own",
                params![vid, id.as_slice(), sequence, *id == own],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn tag(bytes: &[u8]) -> Result<Tag, StoreError> {
    bytes
        .try_into()
        .map_err(|_| StoreError::CorruptRow("version tag length"))
}

fn read_version(conn: &Connection, id: ItemId) -> Result<Option<ItemVersion>, StoreError> {
    type Row = (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>);
    let row: Option<Row> = conn
        .query_row(
            "SELECT content, version, origin, replaces FROM item_versions WHERE item_id = ?1",
            [id.as_bytes().as_slice()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    row.map(|(content, id, origin, replaces)| {
        Ok(ItemVersion {
            content: tag(&content)?,
            id: tag(&id)?,
            origin: tag(&origin)?,
            replaces: replaces.chunks(16).map(tag).collect::<Result<_, _>>()?,
        })
    })
    .transpose()
}

fn write_version(conn: &Connection, id: ItemId, v: &ItemVersion) -> Result<(), StoreError> {
    let replaces: Vec<u8> = v.replaces.iter().flatten().copied().collect();
    conn.execute(
        "INSERT OR REPLACE INTO item_versions (item_id, content, version, origin, replaces)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            id.as_bytes().as_slice(),
            v.content.as_slice(),
            v.id.as_slice(),
            v.origin.as_slice(),
            replaces,
        ],
    )?;
    Ok(())
}
