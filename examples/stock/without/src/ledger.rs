//! On-hand changes, and the levels that follow from them.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, Row, named_params};

use crate::error::StockError;
use crate::orders::hold_cutoff;

#[derive(Clone, Copy)]
pub enum ChangeKind {
    RECEIVED,
    CONFIRMED,
}

impl ChangeKind {
    pub fn as_text(self) -> &'static str {
        match self {
            Self::RECEIVED => "received",
            Self::CONFIRMED => "confirmed",
        }
    }
}

impl FromSql for ChangeKind {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "received" => Ok(Self::RECEIVED),
            "confirmed" => Ok(Self::CONFIRMED),
            unknown => Err(FromSqlError::Other(
                format!("unknown change kind {unknown:?}").into(),
            )),
        }
    }
}

pub struct StockChange {
    pub sku: String,
    pub changed_at: i64,
    pub kind: ChangeKind,
    /// Signed: positive for received stock, negative for a sale.
    pub change: i64,
    pub order_id: Option<String>,
}

pub struct Level {
    pub on_hand: i64,
    pub held: i64,
}

impl Level {
    pub fn available(&self) -> i64 {
        self.on_hand - self.held
    }
}

pub fn record_change(connection: &Connection, change: &StockChange) -> Result<(), StockError> {
    connection.execute(
        "
        INSERT INTO stock_changes (sku, changed_at, kind, change, order_id)
        VALUES (:sku, :changed_at, :kind, :change, :order_id)
        ",
        named_params! {
            ":sku": change.sku,
            ":changed_at": change.changed_at,
            ":kind": change.kind.as_text(),
            ":change": change.change,
            ":order_id": change.order_id,
        },
    )?;
    Ok(())
}

/// Returns `None` for an unknown SKU. This is the only definition of availability.
pub fn load_level(
    connection: &Connection,
    sku: &str,
    now: i64,
) -> Result<Option<Level>, StockError> {
    // SQLite uses the partial index `held_orders` only with the literal 'held'.
    let (on_hand, held): (Option<i64>, i64) = connection.query_row(
        "
        SELECT
            (SELECT SUM(change) FROM stock_changes WHERE sku = :sku),
            (SELECT COALESCE(SUM(l.qty), 0)
               FROM orders o
               JOIN order_lines l ON l.order_id = o.order_id
              WHERE o.status = 'held' AND o.held_at > :cutoff AND l.sku = :sku)
        ",
        named_params! { ":sku": sku, ":cutoff": hold_cutoff(now) },
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(on_hand.map(|on_hand| Level { on_hand, held }))
}

pub fn list_skus(connection: &Connection) -> Result<Vec<String>, StockError> {
    let mut statement =
        connection.prepare("SELECT DISTINCT sku FROM stock_changes ORDER BY sku")?;
    let skus = statement
        .query_map([], |row| row.get("sku"))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(skus)
}

/// Returns the changes in the sequence in which they were committed.
pub fn load_history(connection: &Connection, sku: &str) -> Result<Vec<StockChange>, StockError> {
    let mut statement = connection.prepare(
        "
        SELECT sku, changed_at, kind, change, order_id
          FROM stock_changes
         WHERE sku = :sku
         ORDER BY change_id
        ",
    )?;
    let changes = statement
        .query_map(named_params! { ":sku": sku }, _read_change)?
        .collect::<rusqlite::Result<Vec<StockChange>>>()?;
    Ok(changes)
}

fn _read_change(row: &Row<'_>) -> rusqlite::Result<StockChange> {
    Ok(StockChange {
        sku: row.get("sku")?,
        changed_at: row.get("changed_at")?,
        kind: row.get("kind")?,
        change: row.get("change")?,
        order_id: row.get("order_id")?,
    })
}
