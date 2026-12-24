//! Orders and their holds. Only this module writes `orders` and `order_lines`.

use std::fmt;

use rusqlite::{OptionalExtension, Transaction, named_params};

use crate::cli::OrderLines;
use crate::failure::{Failure, Shortage};
use crate::stock;

const _HOLD_SECONDS: i64 = 900;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    HELD,
    CONFIRMED,
    CANCELLED,
    EXPIRED,
}

impl fmt::Display for OrderStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = match self {
            OrderStatus::HELD => "held",
            OrderStatus::CONFIRMED => "confirmed",
            OrderStatus::CANCELLED => "cancelled",
            OrderStatus::EXPIRED => "expired",
        };
        formatter.write_str(word)
    }
}

pub struct Order {
    pub status: OrderStatus,
    pub lines: OrderLines,
}

/// Holds every line until now + 900, or none. A repeat of a held or confirmed order changes nothing.
pub fn reserve_order(
    transaction: &Transaction,
    now: i64,
    order_id: &str,
    lines: &OrderLines,
) -> Result<(), Failure> {
    // A repeat must not reach the stock check: its own hold can make the SKU look short.
    if let Some(order) = _find_order(transaction, now, order_id)? {
        match order.status {
            OrderStatus::HELD | OrderStatus::CONFIRMED => {
                return _check_repeat(order_id, &order.lines, lines);
            }
            OrderStatus::CANCELLED | OrderStatus::EXPIRED => {}
        }
    }

    _check_stock(transaction, now, lines)?;
    _write_hold(transaction, now + _HOLD_SECONDS, order_id, lines)
}

/// Turns a live hold into a sale. A repeat for a confirmed order changes nothing.
pub fn confirm_order(transaction: &Transaction, now: i64, order_id: &str) -> Result<(), Failure> {
    let order = load_order(transaction, now, order_id)?;
    match order.status {
        OrderStatus::HELD => {
            _save_status(transaction, order_id, OrderStatus::CONFIRMED)?;
            stock::record_sale(transaction, now, order_id, &order.lines)
        }
        OrderStatus::CONFIRMED => Ok(()),
        OrderStatus::CANCELLED | OrderStatus::EXPIRED => Err(Failure::WRONG_STATUS {
            order_id: order_id.to_string(),
            status: order.status,
        }),
    }
}

/// Releases a hold, also an expired one. A repeat for a cancelled order changes nothing.
pub fn cancel_order(transaction: &Transaction, now: i64, order_id: &str) -> Result<(), Failure> {
    let order = load_order(transaction, now, order_id)?;
    match order.status {
        OrderStatus::HELD | OrderStatus::EXPIRED => {
            _save_status(transaction, order_id, OrderStatus::CANCELLED)
        }
        OrderStatus::CANCELLED => Ok(()),
        OrderStatus::CONFIRMED => Err(Failure::WRONG_STATUS {
            order_id: order_id.to_string(),
            status: order.status,
        }),
    }
}

/// The status is the status at `now`, so it can be EXPIRED. Fails with UNKNOWN_ORDER.
pub fn load_order(transaction: &Transaction, now: i64, order_id: &str) -> Result<Order, Failure> {
    _find_order(transaction, now, order_id)?
        .ok_or_else(|| Failure::UNKNOWN_ORDER(order_id.to_string()))
}

/// Same as load_order, but gives None for an unknown order.
fn _find_order(
    transaction: &Transaction,
    now: i64,
    order_id: &str,
) -> Result<Option<Order>, Failure> {
    let status = transaction
        .query_row(
            "SELECT status, expires_at FROM orders WHERE order_id = :order_id",
            named_params! { ":order_id": order_id },
            |row| {
                let stored_status: String = row.get("status")?;
                let is_live = row.get::<_, i64>("expires_at")? > now;
                Ok(_parse_status(&stored_status, is_live))
            },
        )
        .optional()?;
    let Some(status) = status else {
        return Ok(None);
    };

    let lines = _load_lines(transaction, order_id)?;
    Ok(Some(Order { status, lines }))
}

fn _parse_status(stored_status: &str, is_live: bool) -> OrderStatus {
    match stored_status {
        "held" if is_live => OrderStatus::HELD,
        "held" => OrderStatus::EXPIRED,
        "confirmed" => OrderStatus::CONFIRMED,
        "cancelled" => OrderStatus::CANCELLED,
        _ => unreachable!("the CHECK on orders.status refuses {stored_status:?}"),
    }
}

fn _load_lines(transaction: &Transaction, order_id: &str) -> Result<OrderLines, Failure> {
    let mut statement =
        transaction.prepare("SELECT sku, quantity FROM order_lines WHERE order_id = :order_id")?;
    let lines = statement
        .query_map(named_params! { ":order_id": order_id }, |row| {
            Ok((row.get("sku")?, row.get("quantity")?))
        })?
        .collect::<Result<OrderLines, _>>()?;
    Ok(lines)
}

fn _check_repeat(
    order_id: &str,
    stored_lines: &OrderLines,
    lines: &OrderLines,
) -> Result<(), Failure> {
    if stored_lines != lines {
        return Err(Failure::LINES_DIFFER {
            order_id: order_id.to_string(),
        });
    }
    Ok(())
}

/// Fails with every short line, or with the first unknown SKU.
fn _check_stock(transaction: &Transaction, now: i64, lines: &OrderLines) -> Result<(), Failure> {
    let mut shortages = Vec::new();
    for (sku, &wanted) in lines {
        let available = stock::load_level(transaction, now, sku)?.available();
        if wanted > available {
            shortages.push(Shortage {
                sku: sku.clone(),
                wanted,
                available,
            });
        }
    }

    if !shortages.is_empty() {
        return Err(Failure::SHORT_STOCK(shortages));
    }
    Ok(())
}

fn _save_status(
    transaction: &Transaction,
    order_id: &str,
    status: OrderStatus,
) -> Result<(), Failure> {
    transaction.execute(
        "UPDATE orders SET status = :status WHERE order_id = :order_id",
        named_params! { ":order_id": order_id, ":status": status.to_string() },
    )?;
    Ok(())
}

/// Replaces the lines of an earlier hold, if there is one.
fn _write_hold(
    transaction: &Transaction,
    expires_at: i64,
    order_id: &str,
    lines: &OrderLines,
) -> Result<(), Failure> {
    transaction.execute(
        "
        INSERT INTO orders (order_id, status, expires_at)
        VALUES (:order_id, 'held', :expires_at)
        ON CONFLICT (order_id) DO UPDATE
        SET status = excluded.status, expires_at = excluded.expires_at
        ",
        named_params! { ":order_id": order_id, ":expires_at": expires_at },
    )?;
    transaction.execute(
        "DELETE FROM order_lines WHERE order_id = :order_id",
        named_params! { ":order_id": order_id },
    )?;

    let mut statement = transaction.prepare(
        "
        INSERT INTO order_lines (order_id, sku, quantity)
        VALUES (:order_id, :sku, :quantity)
        ",
    )?;
    for (sku, quantity) in lines {
        statement
            .execute(named_params! { ":order_id": order_id, ":sku": sku, ":quantity": quantity })?;
    }
    Ok(())
}
