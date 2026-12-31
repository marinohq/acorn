use std::cell::Cell;
use std::path::Path;
use std::time::Duration;

use core_domain::{ItemId, ItemKind, ItemMeta, ItemPayload, Label, Timestamp, VaultId, VaultInfo};
use core_vault::{SealedItem, UnlockedVault, VaultHeader};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::{StoreError, migrations};

/// How long to wait for another program that uses the database.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);

/// An item exactly as stored: encrypted, or `None` for a tombstone.
pub type StoredItem = (ItemMeta, Option<SealedItem>);

/// SQLite-backed repository for encrypted vault items.
///
/// Only non-secret metadata (IDs, kind, schema version, revision, timestamps, tombstones)
/// and the plaintext [`VaultHeader`] are stored unencrypted. Every item payload is
/// AEAD-encrypted with [`UnlockedVault::seal`] before touching SQLite.
pub struct VaultStore {
    pub(crate) conn: Connection,
    /// SQLite's `data_version` when it was last looked at.
    seen: Cell<i64>,
    /// The log beside the database still holds old content that should be gone.
    old_log: Cell<bool>,
}

impl VaultStore {
    /// Open or create a SQLite vault database at `path` and run migrations.
    ///
    /// # Errors
    /// Returns [`StoreError`] on filesystem, SQLite, or migration failure.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o600);
                let _ = std::fs::set_permissions(path, perms);
            }
        }
        Self::from_connection(conn)
    }

    /// Open an ephemeral in-memory SQLite database (for tests).
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite or migration failure.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Self, StoreError> {
        migrations::migrate(&conn)?;
        let store = Self {
            conn,
            seen: Cell::new(0),
            old_log: Cell::new(false),
        };
        // The last program may have ended before it could.
        store.forget_old_pages(Duration::ZERO);
        store.changed_elsewhere()?;
        Ok(store)
    }

    /// Whether another program wrote to this database since the last call. Then everything read
    /// before is out of date. Also empties the log if that wasn't possible before.
    ///
    /// # Errors
    /// Returns [`StoreError::Sqlite`] if the query fails.
    pub fn changed_elsewhere(&self) -> Result<bool, StoreError> {
        if self.old_log.get() {
            self.forget_old_pages(Duration::ZERO);
        }
        let now = self
            .conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))?;
        Ok(self.seen.replace(now) != now)
    }

    /// A transaction that no other program can write in between.
    pub(crate) fn exclusive(&self) -> Result<Transaction<'_>, StoreError> {
        self.begin("NORMAL")
    }

    fn begin(&self, synchronous: &str) -> Result<Transaction<'_>, StoreError> {
        self.conn.pragma_update(None, "synchronous", synchronous)?;
        Ok(Transaction::new_unchecked(
            &self.conn,
            TransactionBehavior::Immediate,
        )?)
    }

    /// Return the applied schema migration version.
    ///
    /// # Errors
    /// Returns [`StoreError::Sqlite`] if the query fails.
    pub fn schema_version(&self) -> Result<u32, StoreError> {
        let v = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?;
        Ok(v)
    }

    /// Persist a new vault's descriptor and header.
    ///
    /// # Errors
    /// Returns [`StoreError`] on mismatch, serialization, or SQLite failure.
    pub fn create_vault(&self, info: &VaultInfo, header: &VaultHeader) -> Result<(), StoreError> {
        if info.id != header.vault_id {
            return Err(StoreError::VaultMismatch);
        }
        let header_json = serde_json::to_string(header)
            .map_err(|_| StoreError::CorruptRow("vault header serialization"))?;
        self.conn.execute(
            "INSERT INTO vaults (vault_id, name, created_at, header_json) VALUES (?1, ?2, ?3, ?4)",
            params![
                info.id.as_bytes().as_slice(),
                info.name.as_str(),
                info.created_at.0,
                header_json,
            ],
        )?;
        Ok(())
    }

    /// List all vaults stored in this database.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite or corrupt row data.
    pub fn list_vaults(&self) -> Result<Vec<VaultInfo>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT vault_id, name, created_at FROM vaults ORDER BY created_at ASC")?;
        let rows = stmt.query_map([], |r| {
            let id_bytes: Vec<u8> = r.get(0)?;
            let name: String = r.get(1)?;
            let created_at: i64 = r.get(2)?;
            Ok((id_bytes, name, created_at))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id_bytes, name, created_at) = row?;
            let id_arr: [u8; 16] = id_bytes
                .try_into()
                .map_err(|_| StoreError::CorruptRow("vault_id length"))?;
            out.push(VaultInfo {
                id: VaultId::from_bytes(id_arr)?,
                name: Label::new(name)?,
                created_at: Timestamp(created_at),
            });
        }
        Ok(out)
    }

    /// Fetch a vault's descriptor and plaintext [`VaultHeader`].
    ///
    /// # Errors
    /// Returns [`StoreError::VaultNotFound`] if missing, or [`StoreError::CorruptRow`] if invalid.
    pub fn get_vault(&self, vault_id: VaultId) -> Result<(VaultInfo, VaultHeader), StoreError> {
        let row: Option<(String, i64, String)> = self
            .conn
            .query_row(
                "SELECT name, created_at, header_json FROM vaults WHERE vault_id = ?1",
                [vault_id.as_bytes().as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let (name, created_at, header_json) = row.ok_or(StoreError::VaultNotFound(vault_id))?;
        let header: VaultHeader = serde_json::from_str(&header_json)
            .map_err(|_| StoreError::CorruptRow("vault header json"))?;
        let info = VaultInfo {
            id: vault_id,
            name: Label::new(name)?,
            created_at: Timestamp(created_at),
        };
        Ok((info, header))
    }

    /// Replace a vault's header (for password change, recovery rotation, or keychain toggle).
    /// When this returns, the change survives a power cut. The old wrapped keys are gone too, or
    /// will be at the next look or opening, if the disk is full or another program is reading.
    ///
    /// # Errors
    /// - [`StoreError::VaultNotFound`] if no vault with `header.vault_id` exists
    /// - [`StoreError::HeaderChangedElsewhere`] if a password or recovery key that is as new or
    ///   newer was stored since `header` was read. Nothing is written then.
    pub fn update_header(&self, header: &VaultHeader) -> Result<(), StoreError> {
        let tx = self.exclusive_and_lasting()?;
        let (_, stored) = self.get_vault(header.vault_id)?;
        if header.merged(&stored)? != *header {
            return Err(StoreError::HeaderChangedElsewhere);
        }
        write_header(&tx, header)?;
        tx.commit()?;
        // No error from here on: the new password or recovery key is in force.
        self.forget_old_pages(PATIENCE);
        Ok(())
    }

    /// [`VaultStore::exclusive`], and once it is committed not even a power cut undoes it.
    pub(crate) fn exclusive_and_lasting(&self) -> Result<Transaction<'_>, StoreError> {
        self.begin("FULL")
    }

    /// Write everything into the database file and empty the log beside it, which would keep old
    /// content for a while. If it can't be done now, it is tried again later. Waits up to
    /// `patience` for another program that is reading.
    pub(crate) fn forget_old_pages(&self, patience: Duration) {
        let _ = self.conn.busy_timeout(patience);
        let busy = self
            .conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0));
        let _ = self.conn.busy_timeout(PATIENCE);
        self.old_log.set(busy != Ok(0));
    }

    /// Encrypt and insert an item, or replace the version it was made from.
    ///
    /// `meta` is new, or the stored one after [`ItemMeta::bumped`].
    ///
    /// # Errors
    /// Returns [`StoreError::ItemChangedElsewhere`] if the stored item isn't the one before `meta`,
    /// because another program or a sync changed it meanwhile. Nothing is written then.
    /// Otherwise [`StoreError`] if `meta` does not belong to `vault`, encryption or SQLite fails.
    pub fn put_item(
        &self,
        vault: &UnlockedVault,
        meta: &ItemMeta,
        payload: &ItemPayload,
    ) -> Result<(), StoreError> {
        if meta.vault_id != vault.vault_id() {
            return Err(StoreError::VaultMismatch);
        }
        let sealed = vault.seal(meta, payload)?;
        let tx = self.exclusive()?;
        if let Some((stored, _)) = read_stored(&tx, vault.vault_id(), meta.id)?
            && stored.revision.checked_add(1) != Some(meta.revision)
        {
            return Err(StoreError::ItemChangedElsewhere(meta.id));
        }
        write_stored(&tx, vault.vault_id(), &(*meta, Some(sealed)))?;
        tx.commit()?;
        Ok(())
    }

    /// Write a tombstone for an item, erasing its ciphertext and nonce. Deleting one that is
    /// already deleted is fine.
    ///
    /// # Errors
    /// Returns [`StoreError::ItemNotFound`] if the item does not exist in `vault_id`, and
    /// [`StoreError::ItemChangedElsewhere`] if `meta` isn't its latest version.
    pub fn delete_item(&self, vault_id: VaultId, meta: &ItemMeta) -> Result<ItemMeta, StoreError> {
        if meta.vault_id != vault_id {
            return Err(StoreError::VaultMismatch);
        }
        let tx = self.exclusive()?;
        let (stored, _) =
            read_stored(&tx, vault_id, meta.id)?.ok_or(StoreError::ItemNotFound(meta.id))?;
        if stored.deleted {
            return Ok(stored);
        }
        if stored.revision != meta.revision {
            return Err(StoreError::ItemChangedElsewhere(meta.id));
        }
        let tomb = meta.tombstone();
        write_stored(&tx, vault_id, &(tomb, None))?;
        tx.commit()?;
        Ok(tomb)
    }

    /// Fetch and decrypt a single live (non-deleted) item.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite, corruption, or AEAD authentication failure.
    pub fn get_item(
        &self,
        vault: &UnlockedVault,
        item_id: ItemId,
    ) -> Result<Option<(ItemMeta, ItemPayload)>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT item_id, vault_id, kind, schema_version, revision, created_at, updated_at, deleted, nonce, ciphertext
                 FROM items
                 WHERE item_id = ?1 AND vault_id = ?2 AND deleted = 0",
                params![item_id.as_bytes().as_slice(), vault.vault_id().as_bytes().as_slice()],
                parse_raw_row,
            )
            .optional()?;
        let Some(raw) = row else {
            return Ok(None);
        };
        let (meta, sealed) = decode_live_row(raw)?;
        let payload = vault.open(&meta, &sealed)?;
        Ok(Some((meta, payload)))
    }

    /// Fetch and decrypt all live (non-deleted) items in `vault`.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite, corruption, or AEAD authentication failure.
    pub fn list_items(
        &self,
        vault: &UnlockedVault,
    ) -> Result<Vec<(ItemMeta, ItemPayload)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, vault_id, kind, schema_version, revision, created_at, updated_at, deleted, nonce, ciphertext
             FROM items
             WHERE vault_id = ?1 AND deleted = 0
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([vault.vault_id().as_bytes().as_slice()], parse_raw_row)?;
        let mut out = Vec::new();
        for row in rows {
            let (meta, sealed) = decode_live_row(row?)?;
            let payload = vault.open(&meta, &sealed)?;
            out.push((meta, payload));
        }
        Ok(out)
    }

    /// Every item of a vault as stored, tombstones included. Nothing is decrypted.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite failure or a corrupt row.
    pub fn list_stored(&self, vault_id: VaultId) -> Result<Vec<StoredItem>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, vault_id, kind, schema_version, revision, created_at, updated_at, deleted, nonce, ciphertext
             FROM items WHERE vault_id = ?1",
        )?;
        let rows = stmt.query_map([vault_id.as_bytes().as_slice()], parse_raw_row)?;
        rows.map(|row| decode_stored(row?)).collect()
    }

    /// List tombstoned item metadata for `vault_id`.
    ///
    /// # Errors
    /// Returns [`StoreError`] on SQLite or corrupt metadata.
    pub fn list_tombstones(&self, vault_id: VaultId) -> Result<Vec<ItemMeta>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, vault_id, kind, schema_version, revision, created_at, updated_at, deleted, nonce, ciphertext
             FROM items
             WHERE vault_id = ?1 AND deleted = 1
             ORDER BY updated_at ASC",
        )?;
        let rows = stmt.query_map([vault_id.as_bytes().as_slice()], parse_raw_row)?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            out.push(decode_meta(&raw)?);
        }
        Ok(out)
    }
}

pub(crate) fn write_header(conn: &Connection, header: &VaultHeader) -> Result<(), StoreError> {
    let header_json = serde_json::to_string(header)
        .map_err(|_| StoreError::CorruptRow("vault header serialization"))?;
    let changed = conn.execute(
        "UPDATE vaults SET header_json = ?1 WHERE vault_id = ?2",
        params![header_json, header.vault_id.as_bytes().as_slice()],
    )?;
    if changed == 0 {
        return Err(StoreError::VaultNotFound(header.vault_id));
    }
    Ok(())
}

/// An item or its tombstone.
pub(crate) fn read_stored(
    conn: &Connection,
    vault_id: VaultId,
    id: ItemId,
) -> Result<Option<StoredItem>, StoreError> {
    conn.query_row(
        "SELECT item_id, vault_id, kind, schema_version, revision, created_at, updated_at, deleted, nonce, ciphertext
         FROM items WHERE item_id = ?1 AND vault_id = ?2",
        params![id.as_bytes().as_slice(), vault_id.as_bytes().as_slice()],
        parse_raw_row,
    )
    .optional()?
    .map(decode_stored)
    .transpose()
}

/// Write an already encrypted item or a tombstone, whatever was there before.
pub(crate) fn write_stored(
    conn: &Connection,
    vault_id: VaultId,
    (meta, sealed): &StoredItem,
) -> Result<(), StoreError> {
    if meta.vault_id != vault_id {
        return Err(StoreError::VaultMismatch);
    }
    if meta.deleted == sealed.is_some() {
        return Err(StoreError::CorruptRow("tombstone and content disagree"));
    }
    let rev =
        i64::try_from(meta.revision).map_err(|_| StoreError::CorruptRow("revision overflow"))?;
    let changed = conn.execute(
        "INSERT INTO items
            (item_id, vault_id, kind, schema_version, revision, created_at, updated_at, deleted, nonce, ciphertext)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT(item_id) DO UPDATE SET
            kind = excluded.kind,
            schema_version = excluded.schema_version,
            revision = excluded.revision,
            created_at = excluded.created_at,
            updated_at = excluded.updated_at,
            deleted = excluded.deleted,
            nonce = excluded.nonce,
            ciphertext = excluded.ciphertext
         WHERE items.vault_id = excluded.vault_id",
        params![
            meta.id.as_bytes().as_slice(),
            vault_id.as_bytes().as_slice(),
            i64::from(meta.kind.as_u16()),
            i64::from(meta.schema_version),
            rev,
            meta.created_at.0,
            meta.updated_at.0,
            meta.deleted,
            sealed.as_ref().map(|s| s.nonce.as_slice()),
            sealed.as_ref().map(|s| s.ciphertext.as_slice()),
        ],
    )?;
    // The id belongs to an item of another vault in this database.
    if changed == 0 {
        return Err(StoreError::VaultMismatch);
    }
    Ok(())
}

struct RawRow {
    item_id: Vec<u8>,
    vault_id: Vec<u8>,
    kind: i64,
    schema_version: i64,
    revision: i64,
    created_at: i64,
    updated_at: i64,
    deleted: i64,
    nonce: Option<Vec<u8>>,
    ciphertext: Option<Vec<u8>>,
}

fn parse_raw_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawRow> {
    Ok(RawRow {
        item_id: r.get(0)?,
        vault_id: r.get(1)?,
        kind: r.get(2)?,
        schema_version: r.get(3)?,
        revision: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        deleted: r.get(7)?,
        nonce: r.get(8)?,
        ciphertext: r.get(9)?,
    })
}

fn decode_meta(raw: &RawRow) -> Result<ItemMeta, StoreError> {
    let item_arr: [u8; 16] = raw
        .item_id
        .as_slice()
        .try_into()
        .map_err(|_| StoreError::CorruptRow("item_id length"))?;
    let vault_arr: [u8; 16] = raw
        .vault_id
        .as_slice()
        .try_into()
        .map_err(|_| StoreError::CorruptRow("vault_id length"))?;
    let kind_u16 = u16::try_from(raw.kind).map_err(|_| StoreError::CorruptRow("kind range"))?;
    let schema_v = u16::try_from(raw.schema_version)
        .map_err(|_| StoreError::CorruptRow("schema_version range"))?;
    let revision =
        u64::try_from(raw.revision).map_err(|_| StoreError::CorruptRow("revision range"))?;
    Ok(ItemMeta {
        id: ItemId::from_bytes(item_arr)?,
        vault_id: VaultId::from_bytes(vault_arr)?,
        kind: ItemKind::try_from(kind_u16)?,
        schema_version: schema_v,
        revision,
        created_at: Timestamp(raw.created_at),
        updated_at: Timestamp(raw.updated_at),
        deleted: raw.deleted != 0,
    })
}

fn decode_stored(raw: RawRow) -> Result<StoredItem, StoreError> {
    if raw.deleted != 0 {
        return Ok((decode_meta(&raw)?, None));
    }
    decode_live_row(raw).map(|(meta, sealed)| (meta, Some(sealed)))
}

fn decode_live_row(raw: RawRow) -> Result<(ItemMeta, SealedItem), StoreError> {
    let meta = decode_meta(&raw)?;
    let nonce_vec = raw
        .nonce
        .ok_or(StoreError::CorruptRow("missing nonce on live item"))?;
    let nonce: [u8; 24] = nonce_vec
        .try_into()
        .map_err(|_| StoreError::CorruptRow("nonce length"))?;
    let ciphertext = raw
        .ciphertext
        .ok_or(StoreError::CorruptRow("missing ciphertext on live item"))?;
    Ok((meta, SealedItem { nonce, ciphertext }))
}
