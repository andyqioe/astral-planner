//! On-hand counts and their history. Only this module writes `skus` and `stock_changes`.

use rusqlite::{OptionalExtension, Transaction, named_params};

use crate::cli::OrderLines;
use crate::failure::Failure;

pub struct StockLevel {
    pub sku: String,
    pub on_hand: i64,
    pub held: i64,
}

impl StockLevel {
    pub fn available(&self) -> i64 {
        self.on_hand - self.held
    }
}

pub struct StockChange {
    pub epoch: i64,
    pub change: i64,
    /// The order that bought the stock, or None for received stock.
    pub order_id: Option<String>,
}

/// Adds received stock to the SKU, creates the SKU if it is new, and records the change.
pub fn receive_stock(
    transaction: &Transaction,
    now: i64,
    sku: &str,
    quantity: i64,
) -> Result<(), Failure> {
    transaction.execute(
        "
        INSERT INTO skus (sku, on_hand)
        VALUES (:sku, :quantity)
        ON CONFLICT (sku) DO UPDATE SET on_hand = on_hand + excluded.on_hand
        ",
        named_params! { ":sku": sku, ":quantity": quantity },
    )?;
    transaction.execute(
        "
        INSERT INTO stock_changes (sku, epoch, change)
        VALUES (:sku, :now, :quantity)
        ",
        named_params! { ":sku": sku, ":now": now, ":quantity": quantity },
    )?;
    Ok(())
}

/// Takes every line off the shelf and records one change per line.
/// Does not look at the hold: the caller has already checked it.
pub fn record_sale(
    transaction: &Transaction,
    now: i64,
    order_id: &str,
    lines: &OrderLines,
) -> Result<(), Failure> {
    let mut update_statement = transaction.prepare(
        "
        UPDATE skus
        SET on_hand = on_hand - :quantity
        WHERE sku = :sku
        ",
    )?;
    let mut insert_statement = transaction.prepare(
        "
        INSERT INTO stock_changes (sku, epoch, change, order_id)
        VALUES (:sku, :now, -:quantity, :order_id)
        ",
    )?;
    for (sku, quantity) in lines {
        update_statement.execute(named_params! { ":sku": sku, ":quantity": quantity })?;
        insert_statement.execute(named_params! {
            ":sku": sku,
            ":now": now,
            ":quantity": quantity,
            ":order_id": order_id,
        })?;
    }
    Ok(())
}

/// Counts the live holds of all orders. Fails with UNKNOWN_SKU.
pub fn load_level(transaction: &Transaction, now: i64, sku: &str) -> Result<StockLevel, Failure> {
    let level = transaction
        .query_row(
            "
            SELECT
                on_hand,
                (
                    SELECT coalesce(sum(order_lines.quantity), 0)
                    FROM orders
                    JOIN order_lines ON order_lines.order_id = orders.order_id
                    WHERE orders.status = 'held'
                      AND orders.expires_at > :now
                      AND order_lines.sku = skus.sku
                ) AS held
            FROM skus
            WHERE sku = :sku
            ",
            named_params! { ":now": now, ":sku": sku },
            |row| {
                Ok(StockLevel {
                    sku: sku.to_string(),
                    on_hand: row.get("on_hand")?,
                    held: row.get("held")?,
                })
            },
        )
        .optional()?;
    level.ok_or_else(|| Failure::UNKNOWN_SKU(sku.to_string()))
}

/// Returns every SKU, sorted.
pub fn list_levels(transaction: &Transaction, now: i64) -> Result<Vec<StockLevel>, Failure> {
    let mut statement = transaction.prepare("SELECT sku FROM skus ORDER BY sku")?;
    let skus = statement
        .query_map([], |row| row.get("sku"))?
        .collect::<Result<Vec<String>, _>>()?;
    skus.iter()
        .map(|sku| load_level(transaction, now, sku))
        .collect()
}

/// Returns changes in the order in which they were recorded. Fails with UNKNOWN_SKU.
pub fn list_changes(transaction: &Transaction, sku: &str) -> Result<Vec<StockChange>, Failure> {
    let mut statement = transaction.prepare(
        "
        SELECT epoch, change, order_id
        FROM stock_changes
        WHERE sku = :sku
        ORDER BY change_id
        ",
    )?;
    let changes = statement
        .query_map(named_params! { ":sku": sku }, |row| {
            Ok(StockChange {
                epoch: row.get("epoch")?,
                change: row.get("change")?,
                order_id: row.get("order_id")?,
            })
        })?
        .collect::<Result<Vec<StockChange>, _>>()?;

    // Each SKU starts with a receive, so a SKU without changes does not exist.
    if changes.is_empty() {
        return Err(Failure::UNKNOWN_SKU(sku.to_string()));
    }
    Ok(changes)
}
