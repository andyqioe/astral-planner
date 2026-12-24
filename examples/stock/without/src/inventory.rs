use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, Transaction, named_params};

use crate::error::StockError;
use crate::orders::expiry_cutoff;

/// Printed for a change without an order. No order can have this name.
pub const NO_ORDER: &str = "-";

pub enum ChangeKind<'a> {
    RECEIVED,
    CONFIRMED { order_id: &'a str },
}

pub struct StockChange<'a> {
    pub sku: &'a str,
    pub quantity_change: i64,
    pub changed_at: i64,
    pub kind: ChangeKind<'a>,
}

pub fn receive_stock(
    transaction: &Transaction,
    sku: &str,
    quantity: i64,
    now: i64,
) -> Result<(), StockError> {
    let on_hand = _load_on_hand(transaction, sku)?.unwrap_or(0);
    // Check here, because SQLite turns an integer overflow into a floating-point value.
    if on_hand.checked_add(quantity).is_none() {
        return Err(StockError::STOCK_OVERFLOW(sku.to_owned()));
    }
    transaction.execute(
        "INSERT INTO skus (sku, on_hand) VALUES (:sku, 0) ON CONFLICT (sku) DO NOTHING",
        named_params! { ":sku": sku },
    )?;
    let change = StockChange {
        sku,
        quantity_change: quantity,
        changed_at: now,
        kind: ChangeKind::RECEIVED,
    };
    change_stock(transaction, &change)
}

/// The only code that writes `on_hand` or `stock_changes`.
/// It writes both, so the history always adds up to the on-hand count.
pub fn change_stock(transaction: &Transaction, change: &StockChange) -> Result<(), StockError> {
    let (kind_text, order_id) = match change.kind {
        ChangeKind::RECEIVED => ("received", None),
        ChangeKind::CONFIRMED { order_id } => ("confirmed", Some(order_id)),
    };
    transaction.execute(
        "UPDATE skus SET on_hand = on_hand + :quantity_change WHERE sku = :sku",
        named_params! { ":quantity_change": change.quantity_change, ":sku": change.sku },
    )?;
    transaction.execute(
        r#"
        INSERT INTO stock_changes (sku, changed_at, kind, quantity_change, order_id)
        VALUES (:sku, :changed_at, :kind, :quantity_change, :order_id)
        "#,
        named_params! {
            ":sku": change.sku,
            ":changed_at": change.changed_at,
            ":kind": kind_text,
            ":quantity_change": change.quantity_change,
            ":order_id": order_id,
        },
    )?;
    Ok(())
}

/// Loads the on-hand count, and refuses an unknown SKU.
pub fn require_on_hand(transaction: &Transaction, sku: &str) -> Result<i64, StockError> {
    _load_on_hand(transaction, sku)?.ok_or_else(|| StockError::UNKNOWN_SKU(sku.to_owned()))
}

/// Held quantity by SKU. The only query that decides which holds count.
pub fn load_held(transaction: &Transaction, now: i64) -> Result<BTreeMap<String, i64>, StockError> {
    let mut statement = transaction.prepare(
        r#"
        SELECT order_lines.sku, SUM(order_lines.quantity)
        FROM orders
        JOIN order_lines ON order_lines.order_id = orders.order_id
        WHERE orders.status = 'held' AND orders.held_at > :expiry_cutoff
        GROUP BY order_lines.sku
        "#,
    )?;
    let parameters = named_params! { ":expiry_cutoff": expiry_cutoff(now) };
    let rows = statement.query_map(parameters, |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn show_levels(transaction: &Transaction, now: i64) -> Result<String, StockError> {
    let held_by_sku = load_held(transaction, now)?;
    let mut statement = transaction.prepare("SELECT sku, on_hand FROM skus ORDER BY sku")?;
    let mut rows = statement.query([])?;
    let mut output = String::new();
    while let Some(row) = rows.next()? {
        let sku: String = row.get(0)?;
        let on_hand: i64 = row.get(1)?;
        let held = held_by_sku.get(&sku).copied().unwrap_or(0);
        let available = on_hand - held;
        output.push_str(&format!("{sku}\t{on_hand}\t{held}\t{available}\n"));
    }
    Ok(output)
}

pub fn show_history(transaction: &Transaction, sku: &str) -> Result<String, StockError> {
    require_on_hand(transaction, sku)?;
    let mut statement = transaction.prepare(
        r#"
        SELECT changed_at, kind, quantity_change, order_id
        FROM stock_changes
        WHERE sku = :sku
        ORDER BY change_id
        "#,
    )?;
    let mut rows = statement.query(named_params! { ":sku": sku })?;
    let mut output = String::new();
    while let Some(row) = rows.next()? {
        let changed_at: i64 = row.get(0)?;
        let kind: String = row.get(1)?;
        let quantity_change: i64 = row.get(2)?;
        let order_id: Option<String> = row.get(3)?;
        let order_text = order_id.as_deref().unwrap_or(NO_ORDER);
        output.push_str(&format!(
            "{changed_at}\t{kind}\t{quantity_change:+}\t{order_text}\n"
        ));
    }
    Ok(output)
}

/// `None` means that the SKU is unknown.
fn _load_on_hand(transaction: &Transaction, sku: &str) -> Result<Option<i64>, StockError> {
    let on_hand = transaction
        .query_row(
            "SELECT on_hand FROM skus WHERE sku = :sku",
            named_params! { ":sku": sku },
            |row| row.get(0),
        )
        .optional()?;
    Ok(on_hand)
}
