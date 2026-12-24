//! The stock rules and all the SQL.
//! Each function that takes a transaction runs inside it and never commits.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use crate::refusal::{Refusal, Shortage};

const HOLD_SECONDS: i64 = 900;
const LOCK_TIMEOUT: Duration = Duration::from_secs(60);

/// SKU to quantity.
pub type OrderLines = BTreeMap<String, u32>;

#[derive(Clone, Copy, Debug)]
pub enum OrderStatus {
    HELD,
    CONFIRMED,
    CANCELLED,
    /// Calculated from the hold time, never stored.
    EXPIRED,
}

impl fmt::Display for OrderStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            OrderStatus::HELD => "held",
            OrderStatus::CONFIRMED => "confirmed",
            OrderStatus::CANCELLED => "cancelled",
            OrderStatus::EXPIRED => "expired",
        })
    }
}

pub struct Order {
    pub status: OrderStatus,
    pub lines: OrderLines,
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

/// One change to an on-hand count. Received stock has no order.
pub struct StockChange {
    pub changed_at: i64,
    pub change: i64,
    pub order_id: Option<String>,
}

pub fn open_database(db_path: &Path) -> rusqlite::Result<Connection> {
    let connection = Connection::open(db_path)?;
    connection.busy_timeout(LOCK_TIMEOUT)?;
    Ok(connection)
}

pub fn create_tables(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS skus (
            sku TEXT PRIMARY KEY,
            on_hand INTEGER NOT NULL CHECK (on_hand >= 0)
        ) STRICT;

        CREATE TABLE IF NOT EXISTS orders (
            order_id TEXT PRIMARY KEY,
            status TEXT NOT NULL CHECK (status IN ('held', 'confirmed', 'cancelled')),
            held_at INTEGER NOT NULL
        ) STRICT;

        CREATE TABLE IF NOT EXISTS order_lines (
            order_id TEXT NOT NULL REFERENCES orders,
            sku TEXT NOT NULL REFERENCES skus,
            quantity INTEGER NOT NULL CHECK (quantity > 0),
            PRIMARY KEY (order_id, sku)
        ) STRICT;

        CREATE TABLE IF NOT EXISTS stock_changes (
            id INTEGER PRIMARY KEY,
            sku TEXT NOT NULL REFERENCES skus,
            changed_at INTEGER NOT NULL,
            change INTEGER NOT NULL,
            order_id TEXT REFERENCES orders,
            UNIQUE (sku, order_id),
            CHECK ((order_id IS NULL) = (change > 0))
        ) STRICT;
        ",
    )
}

pub fn receive_stock(tx: &Transaction, sku: &str, quantity: u32, now: i64) -> Result<(), Refusal> {
    tx.execute(
        "INSERT INTO skus (sku, on_hand) VALUES (?1, 0) ON CONFLICT DO NOTHING",
        [sku],
    )?;
    let receipt = StockChange {
        changed_at: now,
        change: i64::from(quantity),
        order_id: None,
    };
    _change_stock(tx, sku, &receipt)?;
    Ok(())
}

/// Holds every line for the order, or none of them.
pub fn reserve_order(
    tx: &Transaction,
    order_id: &str,
    lines: &OrderLines,
    now: i64,
) -> Result<(), Refusal> {
    // A repeat must not reach the stock check: its own hold can use all the stock.
    if let Some(order) = _find_order(tx, order_id, now)? {
        match order.status {
            OrderStatus::HELD | OrderStatus::CONFIRMED => {
                return _check_repeat(order_id, &order, lines);
            }
            OrderStatus::CANCELLED | OrderStatus::EXPIRED => {}
        }
    }
    _check_stock(&load_levels(tx, now)?, lines)?;
    _write_hold(tx, order_id, lines, now)?;
    Ok(())
}

/// Turns a hold into a sale.
pub fn confirm_order(tx: &Transaction, order_id: &str, now: i64) -> Result<(), Refusal> {
    let order = load_order(tx, order_id, now)?;
    match order.status {
        OrderStatus::HELD => Ok(_sell_lines(tx, order_id, &order.lines, now)?),
        OrderStatus::CONFIRMED => Ok(()),
        OrderStatus::CANCELLED | OrderStatus::EXPIRED => Err(Refusal::NOT_CONFIRMABLE {
            order_id: order_id.to_string(),
            status: order.status,
        }),
    }
}

/// Releases a hold.
pub fn cancel_order(tx: &Transaction, order_id: &str, now: i64) -> Result<(), Refusal> {
    let order = load_order(tx, order_id, now)?;
    match order.status {
        OrderStatus::HELD | OrderStatus::EXPIRED => {
            Ok(_set_status(tx, order_id, OrderStatus::CANCELLED)?)
        }
        OrderStatus::CANCELLED => Ok(()),
        OrderStatus::CONFIRMED => Err(Refusal::NOT_CANCELLABLE {
            order_id: order_id.to_string(),
        }),
    }
}

/// Returns every SKU with its level.
pub fn load_levels(tx: &Transaction, now: i64) -> rusqlite::Result<BTreeMap<String, Level>> {
    let mut statement = tx.prepare(
        "
        SELECT skus.sku, skus.on_hand, COALESCE(SUM(held_lines.quantity), 0)
        FROM skus
        LEFT JOIN (
            SELECT order_lines.sku, order_lines.quantity
            FROM orders
            JOIN order_lines USING (order_id)
            WHERE orders.status = 'held' AND orders.held_at > ?1
        ) AS held_lines USING (sku)
        GROUP BY skus.sku
        ",
    )?;
    let levels = statement.query_map([_hold_cutoff(now)], |row| {
        let level = Level {
            on_hand: row.get(1)?,
            held: row.get(2)?,
        };
        Ok((row.get(0)?, level))
    })?;
    levels.collect()
}

pub fn load_order(tx: &Transaction, order_id: &str, now: i64) -> Result<Order, Refusal> {
    _find_order(tx, order_id, now)?.ok_or_else(|| Refusal::UNKNOWN_ORDER(order_id.to_string()))
}

/// Returns the on-hand changes of a SKU in the sequence in which they happened.
pub fn load_history(tx: &Transaction, sku: &str) -> Result<Vec<StockChange>, Refusal> {
    let mut statement = tx.prepare(
        "
        SELECT changed_at, change, order_id
        FROM stock_changes
        WHERE sku = ?1
        ORDER BY id
        ",
    )?;
    let changes = statement
        .query_map([sku], |row| {
            Ok(StockChange {
                changed_at: row.get(0)?,
                change: row.get(1)?,
                order_id: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<StockChange>>>()?;
    // Each SKU starts with a receipt, so no change means no SKU.
    if changes.is_empty() {
        return Err(Refusal::UNKNOWN_SKU(sku.to_string()));
    }
    Ok(changes)
}

fn _find_order(tx: &Transaction, order_id: &str, now: i64) -> rusqlite::Result<Option<Order>> {
    let stored_order = tx
        .query_row(
            "SELECT status, held_at FROM orders WHERE order_id = ?1",
            [order_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()?;
    let Some((stored_status, held_at)) = stored_order else {
        return Ok(None);
    };
    let status = match stored_status.as_str() {
        "held" if held_at > _hold_cutoff(now) => OrderStatus::HELD,
        "held" => OrderStatus::EXPIRED,
        "confirmed" => OrderStatus::CONFIRMED,
        "cancelled" => OrderStatus::CANCELLED,
        _ => unreachable!("the CHECK on orders.status permits no other text"),
    };

    let mut statement = tx.prepare("SELECT sku, quantity FROM order_lines WHERE order_id = ?1")?;
    let lines = statement
        .query_map([order_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<OrderLines>>()?;
    Ok(Some(Order { status, lines }))
}

/// Permits a repeated reserve only when it asks for the same lines.
fn _check_repeat(order_id: &str, order: &Order, lines: &OrderLines) -> Result<(), Refusal> {
    if order.lines == *lines {
        return Ok(());
    }
    Err(Refusal::LINES_DIFFER {
        order_id: order_id.to_string(),
        status: order.status,
    })
}

fn _check_stock(levels: &BTreeMap<String, Level>, lines: &OrderLines) -> Result<(), Refusal> {
    let mut shortages = Vec::new();
    for (sku, &wanted) in lines {
        let level = levels
            .get(sku)
            .ok_or_else(|| Refusal::UNKNOWN_SKU(sku.clone()))?;
        let available = level.available();
        if i64::from(wanted) > available {
            shortages.push(Shortage {
                sku: sku.clone(),
                wanted,
                available,
            });
        }
    }
    if shortages.is_empty() {
        return Ok(());
    }
    Err(Refusal::SHORT(shortages))
}

/// Writes a fresh hold over any old hold of the same order.
fn _write_hold(
    tx: &Transaction,
    order_id: &str,
    lines: &OrderLines,
    now: i64,
) -> rusqlite::Result<()> {
    tx.execute(
        "
        INSERT INTO orders (order_id, status, held_at) VALUES (?1, 'held', ?2)
        ON CONFLICT (order_id) DO UPDATE
        SET status = excluded.status, held_at = excluded.held_at
        ",
        params![order_id, now],
    )?;
    tx.execute("DELETE FROM order_lines WHERE order_id = ?1", [order_id])?;
    let mut statement =
        tx.prepare("INSERT INTO order_lines (order_id, sku, quantity) VALUES (?1, ?2, ?3)")?;
    for (sku, quantity) in lines {
        statement.execute(params![order_id, sku, quantity])?;
    }
    Ok(())
}

fn _sell_lines(
    tx: &Transaction,
    order_id: &str,
    lines: &OrderLines,
    now: i64,
) -> rusqlite::Result<()> {
    for (sku, quantity) in lines {
        let sale = StockChange {
            changed_at: now,
            change: -i64::from(*quantity),
            order_id: Some(order_id.to_string()),
        };
        _change_stock(tx, sku, &sale)?;
    }
    _set_status(tx, order_id, OrderStatus::CONFIRMED)
}

fn _set_status(tx: &Transaction, order_id: &str, status: OrderStatus) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE orders SET status = ?2 WHERE order_id = ?1",
        params![order_id, status.to_string()],
    )?;
    Ok(())
}

/// Changes the on-hand count and records the change. Nothing else writes either one.
fn _change_stock(tx: &Transaction, sku: &str, change: &StockChange) -> rusqlite::Result<()> {
    tx.execute(
        "UPDATE skus SET on_hand = on_hand + ?2 WHERE sku = ?1",
        params![sku, change.change],
    )?;
    tx.execute(
        "
        INSERT INTO stock_changes (sku, changed_at, change, order_id)
        VALUES (?1, ?2, ?3, ?4)
        ",
        params![sku, change.changed_at, change.change, change.order_id],
    )?;
    Ok(())
}

/// A hold counts only when it was made after this time.
fn _hold_cutoff(now: i64) -> i64 {
    now - HOLD_SECONDS
}
