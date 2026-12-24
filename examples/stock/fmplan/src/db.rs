use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::failure::Failure;

const _LOCK_WAIT: Duration = Duration::from_secs(60);

/// `orders.status` never stores "expired": a held order with `expires_at <= now` is expired.
const _SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS skus (
    sku     TEXT PRIMARY KEY,
    on_hand INTEGER NOT NULL CHECK (on_hand >= 0)
) STRICT;

CREATE TABLE IF NOT EXISTS orders (
    order_id   TEXT PRIMARY KEY,
    status     TEXT NOT NULL CHECK (status IN ('held', 'confirmed', 'cancelled')),
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS orders_by_expiry ON orders (expires_at);

CREATE TABLE IF NOT EXISTS order_lines (
    order_id TEXT NOT NULL REFERENCES orders (order_id),
    sku      TEXT NOT NULL REFERENCES skus (sku),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    PRIMARY KEY (order_id, sku)
) STRICT, WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS stock_changes (
    change_id INTEGER PRIMARY KEY,
    sku       TEXT NOT NULL REFERENCES skus (sku),
    epoch     INTEGER NOT NULL,
    change    INTEGER NOT NULL,
    order_id  TEXT REFERENCES orders (order_id),
    CHECK ((order_id IS NULL AND change > 0) OR (order_id IS NOT NULL AND change < 0))
) STRICT;
";

/// Opens the file, or creates it. Sets the 60 s lock wait.
pub fn open_connection(db_path: &Path) -> Result<Connection, Failure> {
    let connection = Connection::open(db_path)?;
    connection.busy_timeout(_LOCK_WAIT)?;
    Ok(connection)
}

/// Waits for the write lock, then creates missing tables inside the same transaction.
///
/// Every command starts here, also the ones that only read: a check outside the lock
/// can sell the last item twice, and a late lock upgrade fails with "database is locked".
pub fn begin_exclusive(connection: &mut Connection) -> Result<Transaction<'_>, Failure> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(_SCHEMA)?;
    Ok(transaction)
}
