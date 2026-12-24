//! The rules of each command. One command is one transaction.

use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior};

use crate::args::{Command, Request};
use crate::database::open_database;
use crate::error::StockError;
use crate::ledger::{
    ChangeKind, Level, StockChange, list_skus, load_history, load_level, record_change,
};
use crate::orders::{
    Line, Order, OrderStatus, Shortage, expire_holds, find_order, save_hold, set_status,
};

/// Returns the text for stdout. An error drops the transaction, which rolls it back.
pub fn run_request(request: &Request) -> Result<String, StockError> {
    let mut connection = open_database(&request.db_path)?;
    let behavior = _choose_behavior(&request.command);
    let transaction = connection.transaction_with_behavior(behavior)?;
    // Read the clock only after the lock wait: a hold can expire while this process waits.
    let now = _read_clock(request.now_override)?;
    let output = _run_command(&transaction, &request.command, now)?;
    transaction.commit()?;
    Ok(output)
}

/// A write takes the write lock before it reads, so no other process can change what it checked.
/// A read needs only one snapshot for all its queries.
fn _choose_behavior(command: &Command) -> TransactionBehavior {
    match command {
        Command::RECEIVE { .. }
        | Command::RESERVE { .. }
        | Command::CONFIRM { .. }
        | Command::CANCEL { .. } => TransactionBehavior::Immediate,
        Command::LEVELS | Command::ORDER { .. } | Command::HISTORY { .. } => {
            TransactionBehavior::Deferred
        }
    }
}

fn _read_clock(now_override: Option<i64>) -> Result<i64, StockError> {
    if let Some(now) = now_override {
        return Ok(now);
    }
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StockError::BAD_CLOCK)?;
    i64::try_from(elapsed.as_secs()).map_err(|_| StockError::BAD_CLOCK)
}

fn _run_command(
    connection: &Connection,
    command: &Command,
    now: i64,
) -> Result<String, StockError> {
    match command {
        Command::RECEIVE { sku, qty } => _receive_stock(connection, sku, *qty, now),
        Command::RESERVE { order_id, lines } => _reserve_order(connection, order_id, lines, now),
        Command::CONFIRM { order_id } => _confirm_order(connection, order_id, now),
        Command::CANCEL { order_id } => _cancel_order(connection, order_id, now),
        Command::LEVELS => _print_levels(connection, now),
        Command::HISTORY { sku } => _print_history(connection, sku),
        Command::ORDER { order_id } => _print_order(connection, order_id, now),
    }
}

fn _receive_stock(
    connection: &Connection,
    sku: &str,
    qty: i64,
    now: i64,
) -> Result<String, StockError> {
    let level = load_level(connection, sku, now)?;
    let on_hand = level.map_or(0, |level| level.on_hand);
    if on_hand.checked_add(qty).is_none() {
        return Err(StockError::STOCK_OVERFLOW(sku.to_owned()));
    }
    record_change(
        connection,
        &StockChange {
            sku: sku.to_owned(),
            changed_at: now,
            kind: ChangeKind::RECEIVED,
            change: qty,
            order_id: None,
        },
    )?;
    Ok(String::new())
}

fn _reserve_order(
    connection: &Connection,
    order_id: &str,
    lines: &[Line],
    now: i64,
) -> Result<String, StockError> {
    let order = find_order(connection, order_id, now)?;
    if let Some(active_order) = order.filter(_is_active) {
        return _repeat_reserve(order_id, &active_order, lines);
    }

    // Store the expiry before other orders can take the released stock. Without this, a process
    // with an earlier clock could still confirm the old hold.
    expire_holds(connection, now)?;
    let shortages = _find_shortages(connection, lines, now)?;
    if !shortages.is_empty() {
        return Err(StockError::SHORT(shortages));
    }
    save_hold(connection, order_id, lines, now)?;
    Ok(String::new())
}

/// An active order keeps its lines. Any other order can be reserved again.
fn _is_active(order: &Order) -> bool {
    match order.status {
        OrderStatus::HELD | OrderStatus::CONFIRMED => true,
        OrderStatus::CANCELLED | OrderStatus::EXPIRED => false,
    }
}

/// Changes nothing, so a repeat does not extend the hold.
fn _repeat_reserve(order_id: &str, order: &Order, lines: &[Line]) -> Result<String, StockError> {
    if order.lines != lines {
        return Err(StockError::LINES_DIFFER(order_id.to_owned()));
    }
    Ok(String::new())
}

fn _find_shortages(
    connection: &Connection,
    lines: &[Line],
    now: i64,
) -> Result<Vec<Shortage>, StockError> {
    let mut shortages = Vec::new();
    for line in lines {
        let available = _require_level(connection, &line.sku, now)?.available();
        if line.qty > available {
            shortages.push(Shortage {
                sku: line.sku.clone(),
                wanted: line.qty,
                available,
            });
        }
    }
    Ok(shortages)
}

fn _confirm_order(connection: &Connection, order_id: &str, now: i64) -> Result<String, StockError> {
    let order = _require_order(connection, order_id, now)?;
    match order.status {
        OrderStatus::HELD => _sell_lines(connection, order_id, &order.lines, now),
        OrderStatus::CONFIRMED => Ok(String::new()),
        OrderStatus::CANCELLED | OrderStatus::EXPIRED => Err(StockError::CANNOT_CONFIRM {
            order_id: order_id.to_owned(),
            status: order.status,
        }),
    }
}

fn _sell_lines(
    connection: &Connection,
    order_id: &str,
    lines: &[Line],
    now: i64,
) -> Result<String, StockError> {
    set_status(connection, order_id, OrderStatus::CONFIRMED)?;
    for line in lines {
        record_change(
            connection,
            &StockChange {
                sku: line.sku.clone(),
                changed_at: now,
                kind: ChangeKind::CONFIRMED,
                change: -line.qty,
                order_id: Some(order_id.to_owned()),
            },
        )?;
    }
    Ok(String::new())
}

fn _cancel_order(connection: &Connection, order_id: &str, now: i64) -> Result<String, StockError> {
    let order = _require_order(connection, order_id, now)?;
    match order.status {
        OrderStatus::HELD | OrderStatus::EXPIRED => {
            set_status(connection, order_id, OrderStatus::CANCELLED)?;
            Ok(String::new())
        }
        OrderStatus::CANCELLED => Ok(String::new()),
        OrderStatus::CONFIRMED => Err(StockError::CANNOT_CANCEL {
            order_id: order_id.to_owned(),
        }),
    }
}

fn _print_levels(connection: &Connection, now: i64) -> Result<String, StockError> {
    let mut output = String::new();
    for sku in list_skus(connection)? {
        let level = _require_level(connection, &sku, now)?;
        let (on_hand, held, available) = (level.on_hand, level.held, level.available());
        output.push_str(&format!("{sku}\t{on_hand}\t{held}\t{available}\n"));
    }
    Ok(output)
}

fn _require_level(connection: &Connection, sku: &str, now: i64) -> Result<Level, StockError> {
    load_level(connection, sku, now)?.ok_or_else(|| StockError::UNKNOWN_SKU(sku.to_owned()))
}

fn _require_order(connection: &Connection, order_id: &str, now: i64) -> Result<Order, StockError> {
    find_order(connection, order_id, now)?
        .ok_or_else(|| StockError::UNKNOWN_ORDER(order_id.to_owned()))
}

fn _print_order(connection: &Connection, order_id: &str, now: i64) -> Result<String, StockError> {
    let order = _require_order(connection, order_id, now)?;
    let mut output = format!("{}\n", order.status.as_text());
    for Line { sku, qty } in &order.lines {
        output.push_str(&format!("{sku}\t{qty}\n"));
    }
    Ok(output)
}

fn _print_history(connection: &Connection, sku: &str) -> Result<String, StockError> {
    let changes = load_history(connection, sku)?;
    if changes.is_empty() {
        return Err(StockError::UNKNOWN_SKU(sku.to_owned()));
    }
    Ok(changes.iter().map(_format_change).collect())
}

fn _format_change(change: &StockChange) -> String {
    let changed_at = change.changed_at;
    let kind = change.kind.as_text();
    let signed_change = change.change;
    let order_id = change.order_id.as_deref().unwrap_or("-");
    format!("{changed_at}\t{kind}\t{signed_change:+}\t{order_id}\n")
}
