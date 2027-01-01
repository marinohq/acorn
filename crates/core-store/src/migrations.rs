use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::StoreError;

pub const CURRENT_SCHEMA_VERSION: u32 = 4;

const MIGRATION_V1: &str = r"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY NOT NULL
);

CREATE TABLE IF NOT EXISTS vaults (
    vault_id    BLOB PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    header_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS items (
    item_id        BLOB PRIMARY KEY NOT NULL,
    vault_id       BLOB NOT NULL,
    kind           INTEGER NOT NULL,
    schema_version INTEGER NOT NULL,
    revision       INTEGER NOT NULL,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    deleted        INTEGER NOT NULL DEFAULT 0,
    nonce          BLOB,
    ciphertext     BLOB,
    FOREIGN KEY (vault_id) REFERENCES vaults(vault_id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_items_vault_deleted
    ON items(vault_id, deleted, kind);
";

/// Kept for databases that stopped here. V3 drops both tables again.
const MIGRATION_V2: &str = r"
CREATE TABLE IF NOT EXISTS sync_folders (
    vault_id      BLOB NOT NULL,
    folder        TEXT NOT NULL,
    sequence      INTEGER NOT NULL,
    header_digest BLOB NOT NULL,
    PRIMARY KEY (vault_id, folder),
    FOREIGN KEY (vault_id) REFERENCES vaults(vault_id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS sync_items (
    vault_id BLOB NOT NULL,
    folder   TEXT NOT NULL,
    item_id  BLOB NOT NULL,
    digest   BLOB NOT NULL,
    PRIMARY KEY (vault_id, folder, item_id),
    FOREIGN KEY (vault_id, folder) REFERENCES sync_folders(vault_id, folder) ON DELETE CASCADE
);
";

/// Which version of each item this device has, and which devices write to the sync folder
/// (localspace/decisions/0010). No secrets: ids and keyed hashes. The dropped tables only held
/// what was agreed on with folders in a format that is no longer read.
const MIGRATION_V3: &str = r"
DROP TABLE IF EXISTS sync_items;
DROP TABLE IF EXISTS sync_folders;

CREATE TABLE item_versions (
    item_id  BLOB PRIMARY KEY NOT NULL,
    content  BLOB NOT NULL,
    version  BLOB NOT NULL,
    origin   BLOB NOT NULL,
    replaces BLOB NOT NULL,
    FOREIGN KEY (item_id) REFERENCES items(item_id) ON DELETE CASCADE
);

CREATE TABLE sync_devices (
    vault_id  BLOB NOT NULL,
    device_id BLOB NOT NULL,
    sequence  INTEGER NOT NULL,
    is_own    INTEGER NOT NULL,
    PRIMARY KEY (vault_id, device_id),
    FOREIGN KEY (vault_id) REFERENCES vaults(vault_id) ON DELETE CASCADE
);
";

/// Whether a device's file is known not to be in the folder, so that only a new loss is told.
const MIGRATION_V4: &str = "
ALTER TABLE sync_devices ADD COLUMN gone INTEGER NOT NULL DEFAULT 0;
";

pub fn migrate(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA secure_delete = ON;",
    )?;

    // Another program may be doing the same right now, so look only once it can't write.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let has_table: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",
        [],
        |r| r.get(0),
    )?;
    let current: u32 = if has_table {
        tx.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |r| r.get(0),
        )?
    } else {
        0
    };
    if current > CURRENT_SCHEMA_VERSION {
        return Err(StoreError::NewerDatabase(current));
    }
    for (version, sql) in [
        (1, MIGRATION_V1),
        (2, MIGRATION_V2),
        (3, MIGRATION_V3),
        (4, MIGRATION_V4),
    ] {
        if current < version {
            tx.execute_batch(sql)?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations (version) VALUES (?1)",
                [version],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}
