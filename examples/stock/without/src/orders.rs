//! Orders, their lines, and the rule for how long a hold lasts.

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, named_params};

use crate::error::StockError;

const HOLD_SECONDS: i64 = 900;

#[derive(Clone, Copy, Debug)]
pub enum OrderStatus {
    HELD,
    CONFIRMED,
    CANCELLED,
    EXPIRED,
}

impl OrderStatus {
    pub fn as_text(self) -> &'static str {
        match self {
            Self::HELD => "held",
            Self::CONFIRMED => "confirmed",
            Self::CANCELLED => "cancelled",
            Self::EXPIRED => "expired",
        }
    }
}

impl FromSql for OrderStatus {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        match value.as_str()? {
            "held" => Ok(Self::HELD),
            "confirmed" => Ok(Self::CONFIRMED),
            "cancelled" => Ok(Self::CANCELLED),
            "expired" => Ok(Self::EXPIRED),
            unknown => Err(FromSqlError::Other(
                format!("unknown order status {unknown:?}").into(),
            )),
        }
    }
}

#[derive(PartialEq)]
pub struct Line {
    pub sku: String,
    pub qty: i64,
}

pub struct Order {
    pub status: OrderStatus,
    /// Sorted by SKU.
    pub lines: Vec<Line>,
}

/// A line that asks for more than the available stock.
#[derive(Debug)]
pub struct Shortage {
    pub sku: String,
    pub wanted: i64,
    pub available: i64,
}

/// A hold counts only when its `held_at` is later than this time.
pub fn hold_cutoff(now: i64) -> i64 {
    now - HOLD_SECONDS
}

/// Returns the order with its effective status: a hold that ran out is `EXPIRED`, also when no
/// command has stored that yet.
pub fn find_order(
    connection: &Connection,
    order_id: &str,
    now: i64,
) -> Result<Option<Order>, StockError> {
    let stored_order: Option<(OrderStatus, i64)> = connection
        .query_row(
            "SELECT status, held_at FROM orders WHERE order_id = :order_id",
            named_params! { ":order_id": order_id },
            |row| Ok((row.get("status")?, row.get("held_at")?)),
        )
        .optional()?;
    let Some((stored_status, held_at)) = stored_order else {
        return Ok(None);
    };
    Ok(Some(Order {
        status: _derive_status(stored_status, held_at, now),
        lines: _load_lines(connection, order_id)?,
    }))
}

fn _derive_status(stored_status: OrderStatus, held_at: i64, now: i64) -> OrderStatus {
    match stored_status {
        OrderStatus::HELD if held_at <= hold_cutoff(now) => OrderStatus::EXPIRED,
        OrderStatus::HELD
        | OrderStatus::CONFIRMED
        | OrderStatus::CANCELLED
        | OrderStatus::EXPIRED => stored_status,
    }
}

fn _load_lines(connection: &Connection, order_id: &str) -> Result<Vec<Line>, StockError> {
    let mut statement = connection
        .prepare("SELECT sku, qty FROM order_lines WHERE order_id = :order_id ORDER BY sku")?;
    let lines = statement
        .query_map(named_params! { ":order_id": order_id }, _read_line)?
        .collect::<rusqlite::Result<Vec<Line>>>()?;
    Ok(lines)
}

fn _read_line(row: &Row<'_>) -> rusqlite::Result<Line> {
    Ok(Line {
        sku: row.get("sku")?,
        qty: row.get("qty")?,
    })
}

/// Stores `expired` for every hold that ran out, so that a process with an earlier clock cannot use it.
pub fn expire_holds(connection: &Connection, now: i64) -> Result<(), StockError> {
    // SQLite uses the partial index `held_orders` only with the literal 'held'.
    connection.execute(
        "
        UPDATE orders
           SET status = 'expired'
         WHERE status = 'held' AND held_at <= :cutoff
        ",
        named_params! { ":cutoff": hold_cutoff(now) },
    )?;
    Ok(())
}

/// Starts a fresh hold, and replaces the lines of an earlier one.
pub fn save_hold(
    connection: &Connection,
    order_id: &str,
    lines: &[Line],
    now: i64,
) -> Result<(), StockError> {
    connection.execute(
        "
        INSERT INTO orders (order_id, status, held_at)
        VALUES (:order_id, 'held', :now)
        ON CONFLICT (order_id) DO UPDATE
           SET status = excluded.status, held_at = excluded.held_at
        ",
        named_params! { ":order_id": order_id, ":now": now },
    )?;
    connection.execute(
        "DELETE FROM order_lines WHERE order_id = :order_id",
        named_params! { ":order_id": order_id },
    )?;
    let mut statement = connection
        .prepare("INSERT INTO order_lines (order_id, sku, qty) VALUES (:order_id, :sku, :qty)")?;
    for Line { sku, qty } in lines {
        statement.execute(named_params! { ":order_id": order_id, ":sku": sku, ":qty": qty })?;
    }
    Ok(())
}

pub fn set_status(
    connection: &Connection,
    order_id: &str,
    status: OrderStatus,
) -> Result<(), StockError> {
    connection.execute(
        "UPDATE orders SET status = :status WHERE order_id = :order_id",
        named_params! { ":order_id": order_id, ":status": status.as_text() },
    )?;
    Ok(())
}
