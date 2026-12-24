//! Opens the SQLite file and creates its schema.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, TransactionBehavior};

use crate::error::StockError;

/// Finite, so that a stuck process does not block the checkout forever.
const LOCK_TIMEOUT: Duration = Duration::from_secs(60);

/// The value of `user_version` that `SCHEMA` sets.
const SCHEMA_VERSION: i64 = 1;

const SCHEMA: &str = "
    CREATE TABLE orders (
        order_id TEXT PRIMARY KEY NOT NULL,
        status   TEXT NOT NULL CHECK (status IN ('held', 'confirmed', 'cancelled', 'expired')),
        held_at  INTEGER NOT NULL CHECK (held_at >= 0)
    ) STRICT;

    CREATE INDEX held_orders ON orders (held_at) WHERE status = 'held';

    CREATE TABLE order_lines (
        order_id TEXT NOT NULL REFERENCES orders (order_id),
        sku      TEXT NOT NULL,
        qty      INTEGER NOT NULL CHECK (qty > 0),
        PRIMARY KEY (order_id, sku)
    ) STRICT, WITHOUT ROWID;

    -- Append-only. The on-hand count of a SKU is the sum of its changes.
    CREATE TABLE stock_changes (
        change_id  INTEGER PRIMARY KEY,
        sku        TEXT NOT NULL,
        changed_at INTEGER NOT NULL,
        kind       TEXT NOT NULL,
        change     INTEGER NOT NULL,
        order_id   TEXT REFERENCES orders (order_id),
        UNIQUE (order_id, sku),
        CHECK (
            (kind = 'received' AND change > 0 AND order_id IS NULL)
            OR (kind = 'confirmed' AND change < 0 AND order_id IS NOT NULL)
        )
    ) STRICT;

    CREATE INDEX sku_changes ON stock_changes (sku);

    PRAGMA user_version = 1;
";

pub fn open_database(path: &Path) -> Result<Connection, StockError> {
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(LOCK_TIMEOUT)?;
    connection.pragma_update(None, "foreign_keys", true)?;
    _apply_schema(&mut connection)?;
    Ok(connection)
}

fn _apply_schema(connection: &mut Connection) -> Result<(), StockError> {
    if _has_schema(connection)? {
        return Ok(());
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another process can create the schema while this one waits for the lock, so check again.
    if _has_schema(&transaction)? {
        return Ok(());
    }
    transaction.execute_batch(SCHEMA)?;
    transaction.commit()?;
    Ok(())
}

fn _has_schema(connection: &Connection) -> Result<bool, StockError> {
    let version: i64 =
        connection.pragma_query_value(None, "user_version", |row| row.get("user_version"))?;
    if version > SCHEMA_VERSION {
        return Err(StockError::NEWER_DATABASE);
    }
    Ok(version == SCHEMA_VERSION)
}
