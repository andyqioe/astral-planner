use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::error::StockError;

const LOCK_TIMEOUT: Duration = Duration::from_secs(60);
const SCHEMA_VERSION: i64 = 1;

pub enum Access {
    READ,
    WRITE,
}

pub fn open_database(path: &Path) -> Result<Connection, StockError> {
    let mut connection = Connection::open(path)?;
    // Set the timeout first: even the pragmas and the schema check can meet a lock.
    connection.busy_timeout(LOCK_TIMEOUT)?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "synchronous", "EXTRA")?;

    if !_needs_schema(&connection)? {
        return Ok(connection);
    }
    let transaction = begin_transaction(&mut connection, Access::WRITE)?;
    // Check again: another process can create the schema while this one waits for the lock.
    if _needs_schema(&transaction)? {
        transaction.execute_batch(include_str!("schema.sql"))?;
    }
    transaction.commit()?;
    Ok(connection)
}

pub fn begin_transaction(
    connection: &mut Connection,
    access: Access,
) -> Result<Transaction<'_>, StockError> {
    let behavior = match access {
        Access::READ => TransactionBehavior::Deferred,
        // Take the write lock before the first read, so no two processes see the same free item.
        Access::WRITE => TransactionBehavior::Immediate,
    };
    Ok(connection.transaction_with_behavior(behavior)?)
}

fn _needs_schema(connection: &Connection) -> Result<bool, StockError> {
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StockError::NEWER_SCHEMA);
    }
    Ok(version < SCHEMA_VERSION)
}
