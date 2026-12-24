use std::collections::BTreeMap;
use std::fmt;

use rusqlite::types::{FromSql, FromSqlError, FromSqlResult, ValueRef};
use rusqlite::{OptionalExtension, Transaction, named_params};

use crate::error::StockError;
use crate::inventory::{ChangeKind, StockChange, change_stock, load_held, require_on_hand};

const HOLD_SECONDS: i64 = 900;

/// Quantity by SKU. Two values are equal when their lines are equal in any argument order.
pub type OrderLines = BTreeMap<String, i64>;

#[derive(Debug, Clone, Copy)]
pub enum OrderStatus {
    HELD,
    CONFIRMED,
    CANCELLED,
    EXPIRED,
}

#[derive(Debug, Clone, Copy)]
pub enum OrderAction {
    CONFIRM,
    CANCEL,
}

#[derive(Debug)]
pub struct Shortage {
    pub sku: String,
    pub wanted: i64,
    pub available: i64,
}

struct Order {
    status: OrderStatus,
    lines: OrderLines,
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

impl OrderAction {
    pub fn as_text(self) -> &'static str {
        match self {
            Self::CONFIRM => "confirm",
            Self::CANCEL => "cancel",
        }
    }
}

impl FromSql for OrderStatus {
    fn column_result(value: ValueRef) -> FromSqlResult<Self> {
        match value.as_str()? {
            "held" => Ok(Self::HELD),
            "confirmed" => Ok(Self::CONFIRMED),
            "cancelled" => Ok(Self::CANCELLED),
            "expired" => Ok(Self::EXPIRED),
            text => Err(FromSqlError::Other(
                format!("unknown order status {text:?}").into(),
            )),
        }
    }
}

impl fmt::Display for Shortage {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "{}: not enough stock, wanted {}, available {}",
            self.sku, self.wanted, self.available
        )
    }
}

/// A hold is live if and only if its `held_at` is greater than this cutoff.
pub fn expiry_cutoff(now: i64) -> i64 {
    now - HOLD_SECONDS
}

pub fn reserve_order(
    transaction: &Transaction,
    order_id: &str,
    lines: &OrderLines,
    now: i64,
) -> Result<(), StockError> {
    if let Some(order) = _load_order(transaction, order_id, now)? {
        match order.status {
            OrderStatus::HELD | OrderStatus::CONFIRMED => {
                return _check_repeat(order_id, &order.lines, lines);
            }
            OrderStatus::CANCELLED | OrderStatus::EXPIRED => {}
        }
    }

    let stock = _load_stock(transaction, lines)?;
    // Store expiry permanently: a clock that moves backwards must not revive a hold
    // whose stock goes to this order. A refusal rolls this back.
    _expire_holds(transaction, now)?;
    let held_by_sku = load_held(transaction, now)?;
    let shortages = _find_shortages(lines, &stock, &held_by_sku);
    if !shortages.is_empty() {
        return Err(StockError::STOCK_SHORT(shortages));
    }
    _store_hold(transaction, order_id, lines, now)
}

pub fn confirm_order(
    transaction: &Transaction,
    order_id: &str,
    now: i64,
) -> Result<(), StockError> {
    let order = _require_order(transaction, order_id, now)?;
    match order.status {
        OrderStatus::CONFIRMED => Ok(()),
        OrderStatus::EXPIRED | OrderStatus::CANCELLED => Err(StockError::ORDER_CLOSED {
            order_id: order_id.to_owned(),
            status: order.status,
            action: OrderAction::CONFIRM,
        }),
        OrderStatus::HELD => _sell_lines(transaction, order_id, &order.lines, now),
    }
}

pub fn cancel_order(transaction: &Transaction, order_id: &str, now: i64) -> Result<(), StockError> {
    let order = _require_order(transaction, order_id, now)?;
    match order.status {
        OrderStatus::CANCELLED => Ok(()),
        OrderStatus::CONFIRMED => Err(StockError::ORDER_CLOSED {
            order_id: order_id.to_owned(),
            status: order.status,
            action: OrderAction::CANCEL,
        }),
        OrderStatus::HELD | OrderStatus::EXPIRED => {
            _store_status(transaction, order_id, OrderStatus::CANCELLED)
        }
    }
}

pub fn show_order(
    transaction: &Transaction,
    order_id: &str,
    now: i64,
) -> Result<String, StockError> {
    let order = _require_order(transaction, order_id, now)?;
    let mut output = format!("{}\n", order.status.as_text());
    for (sku, quantity) in &order.lines {
        output.push_str(&format!("{sku}\t{quantity}\n"));
    }
    Ok(output)
}

fn _require_order(
    transaction: &Transaction,
    order_id: &str,
    now: i64,
) -> Result<Order, StockError> {
    _load_order(transaction, order_id, now)?
        .ok_or_else(|| StockError::UNKNOWN_ORDER(order_id.to_owned()))
}

/// Reports an overdue hold as `EXPIRED`, also when the database still stores it as `held`.
fn _load_order(
    transaction: &Transaction,
    order_id: &str,
    now: i64,
) -> Result<Option<Order>, StockError> {
    let stored_order = transaction
        .query_row(
            "SELECT status, held_at FROM orders WHERE order_id = :order_id",
            named_params! { ":order_id": order_id },
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((stored_status, held_at)) = stored_order else {
        return Ok(None);
    };
    let status = _apply_expiry(stored_status, held_at, now);
    let lines = _load_lines(transaction, order_id)?;
    Ok(Some(Order { status, lines }))
}

fn _apply_expiry(stored_status: OrderStatus, held_at: i64, now: i64) -> OrderStatus {
    match stored_status {
        OrderStatus::HELD if held_at <= expiry_cutoff(now) => OrderStatus::EXPIRED,
        OrderStatus::HELD
        | OrderStatus::CONFIRMED
        | OrderStatus::CANCELLED
        | OrderStatus::EXPIRED => stored_status,
    }
}

fn _load_lines(transaction: &Transaction, order_id: &str) -> Result<OrderLines, StockError> {
    let mut statement =
        transaction.prepare("SELECT sku, quantity FROM order_lines WHERE order_id = :order_id")?;
    let parameters = named_params! { ":order_id": order_id };
    let rows = statement.query_map(parameters, |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// A repeated reserve succeeds only with the same lines, and changes nothing.
fn _check_repeat(
    order_id: &str,
    stored_lines: &OrderLines,
    lines: &OrderLines,
) -> Result<(), StockError> {
    if stored_lines != lines {
        return Err(StockError::LINES_DIFFER(order_id.to_owned()));
    }
    Ok(())
}

/// Loads the on-hand count for each line, and refuses an unknown SKU.
fn _load_stock<'a>(
    transaction: &Transaction,
    lines: &'a OrderLines,
) -> Result<BTreeMap<&'a str, i64>, StockError> {
    let mut stock = BTreeMap::new();
    for sku in lines.keys() {
        let on_hand = require_on_hand(transaction, sku)?;
        stock.insert(sku.as_str(), on_hand);
    }
    Ok(stock)
}

fn _expire_holds(transaction: &Transaction, now: i64) -> Result<(), StockError> {
    transaction.execute(
        r#"
        UPDATE orders SET status = 'expired'
        WHERE status = 'held' AND held_at <= :expiry_cutoff
        "#,
        named_params! { ":expiry_cutoff": expiry_cutoff(now) },
    )?;
    Ok(())
}

fn _find_shortages(
    lines: &OrderLines,
    stock: &BTreeMap<&str, i64>,
    held_by_sku: &BTreeMap<String, i64>,
) -> Vec<Shortage> {
    let mut shortages = Vec::new();
    for (sku, &wanted) in lines {
        let held = held_by_sku.get(sku).copied().unwrap_or(0);
        let available = stock[sku.as_str()] - held;
        if wanted > available {
            shortages.push(Shortage {
                sku: sku.clone(),
                wanted,
                available,
            });
        }
    }
    shortages
}

fn _sell_lines(
    transaction: &Transaction,
    order_id: &str,
    lines: &OrderLines,
    now: i64,
) -> Result<(), StockError> {
    for (sku, quantity) in lines {
        let change = StockChange {
            sku,
            quantity_change: -quantity,
            changed_at: now,
            kind: ChangeKind::CONFIRMED { order_id },
        };
        change_stock(transaction, &change)?;
    }
    _store_status(transaction, order_id, OrderStatus::CONFIRMED)
}

fn _store_status(
    transaction: &Transaction,
    order_id: &str,
    status: OrderStatus,
) -> Result<(), StockError> {
    transaction.execute(
        "UPDATE orders SET status = :status WHERE order_id = :order_id",
        named_params! { ":status": status.as_text(), ":order_id": order_id },
    )?;
    Ok(())
}

/// Writes a fresh hold. The new lines replace the lines of an expired or cancelled order.
fn _store_hold(
    transaction: &Transaction,
    order_id: &str,
    lines: &OrderLines,
    now: i64,
) -> Result<(), StockError> {
    transaction.execute(
        r#"
        INSERT INTO orders (order_id, status, held_at)
        VALUES (:order_id, :status, :held_at)
        ON CONFLICT (order_id) DO UPDATE
        SET status = excluded.status, held_at = excluded.held_at
        "#,
        named_params! { ":order_id": order_id, ":status": OrderStatus::HELD.as_text(), ":held_at": now },
    )?;
    transaction.execute(
        "DELETE FROM order_lines WHERE order_id = :order_id",
        named_params! { ":order_id": order_id },
    )?;
    let mut statement = transaction.prepare(
        r#"
        INSERT INTO order_lines (order_id, sku, quantity)
        VALUES (:order_id, :sku, :quantity)
        "#,
    )?;
    for (sku, quantity) in lines {
        statement
            .execute(named_params! { ":order_id": order_id, ":sku": sku, ":quantity": quantity })?;
    }
    Ok(())
}
