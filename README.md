# fmplan

**Tired of your agent overengineering everything?**

A Claude Code skill that plans long tasks in four short documents: design, details, tests, and build order.

<p>
<picture>
<source media="(max-width: 600px)" srcset="assets/score-narrow.png">
<img src="assets/score.png" width="812" alt="Blind judge score, 5 is best, fmplan then without. Taste, could you mistake what a function does: 3.8 and 3.8. Simplicity, is there anything nobody asked for: 4.2 and 3.4. Useful tests, can each test catch a real bug: 4.4 and 4.0. Test relevancy, do tests protect what hurts most: 4.2 and 3.8.">
</picture>
<img src="assets/code.png" width="404" alt="Lines of code: fmplan 3,075, without 3,953.">
<img src="assets/wins.png" width="404" alt="Judge's preferred build: fmplan 5, without 1.">
<img src="assets/bugs.png" width="404" alt="Planted bugs caught, of 67: fmplan 64, without 61.">
<img src="assets/time.png" width="404" alt="Minutes to plan: fmplan 5.3, without 2.9.">
</p>

<sub>Six matched pairs of builds on four tasks, one run each, with an AI judge. The skill was tuned on three of the tasks. All builds passed the same hidden checks. Cards made with <a href="https://github.com/0kzh/glisse">Glisse</a>.</sub>

## Compare the code

One of the pairs, in Rust: [the task](examples/stock/TASK.md), [fmplan](examples/stock/fmplan), [without](examples/stock/without).

<sub>This is the pair where the judge preferred the build without fmplan. If the clock moves backwards, the fmplan build can promise one item to two orders.</sub>

<details>
<summary><b>Reserve an order</b></summary>

**fmplan** - [`src/ledger.rs`](examples/stock/fmplan/src/ledger.rs)

```rust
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
```

**without** - [`src/orders.rs`](examples/stock/without/src/orders.rs)

```rust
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
```

</details>

<details>
<summary><b>Check the stock</b></summary>

**fmplan** - [`src/ledger.rs`](examples/stock/fmplan/src/ledger.rs)

```rust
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

/// A hold counts only when it was made after this time.
fn _hold_cutoff(now: i64) -> i64 {
    now - HOLD_SECONDS
}
```

**without** - [`src/orders.rs`](examples/stock/without/src/orders.rs), [`src/inventory.rs`](examples/stock/without/src/inventory.rs)

```rust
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

/// A hold is live if and only if its `held_at` is greater than this cutoff.
pub fn expiry_cutoff(now: i64) -> i64 {
    now - HOLD_SECONDS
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
```

</details>

<details>
<summary><b>Confirm an order</b></summary>

**fmplan** - [`src/ledger.rs`](examples/stock/fmplan/src/ledger.rs)

```rust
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
```

**without** - [`src/orders.rs`](examples/stock/without/src/orders.rs), [`src/inventory.rs`](examples/stock/without/src/inventory.rs)

```rust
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
```

</details>

<details>
<summary><b>Load an order</b></summary>

**fmplan** - [`src/ledger.rs`](examples/stock/fmplan/src/ledger.rs)

```rust
pub fn load_order(tx: &Transaction, order_id: &str, now: i64) -> Result<Order, Refusal> {
    _find_order(tx, order_id, now)?.ok_or_else(|| Refusal::UNKNOWN_ORDER(order_id.to_string()))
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
```

**without** - [`src/orders.rs`](examples/stock/without/src/orders.rs)

```rust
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
```

</details>

<details>
<summary><b>Test: the last items</b></summary>

**fmplan** - [`tests/concurrency.rs`](examples/stock/fmplan/tests/concurrency.rs)

```rust
#[test]
fn t02_last_items_once() {
    let shop = Shop::new("t02");
    shop.run("receive A 10").accepted();
    let commands: Vec<String> = (0..50)
        .map(|index| format!("reserve O{index} A=1"))
        .collect();

    let (held, short): (Vec<Finished>, Vec<Finished>) = shop
        .run_together(&commands)
        .into_iter()
        .partition(|finished| finished.code == Some(0));

    assert_eq!(held.len(), 10);
    assert_eq!(short.len(), 40);
    for finished in short {
        assert_eq!(finished.refused(), "short of A: wanted 1, available 0\n");
    }
    assert_eq!(shop.run("levels").accepted(), "A\t10\t10\t0\n");
}
```

**without** - [`tests/concurrency.rs`](examples/stock/without/tests/concurrency.rs)

```rust
#[test]
fn reserves_never_oversell() {
    let shop = TestShop::create("reserves_never_oversell");
    shop.succeed(1000, "receive X 10");
    let commands: Vec<String> = (0..PROCESS_COUNT)
        .map(|index| format!("reserve O{index} X=1"))
        .collect();
    let outputs = run_together(&shop, 1000, &commands);
    assert_eq!(count_successes(&outputs), 10);
    for output in outputs.iter().filter(|output| !output.status.success()) {
        let stderr = read_text(&output.stderr);
        assert_eq!(stderr, "X: not enough stock, wanted 1, available 0\n");
    }
    assert_eq!(shop.succeed(1000, "levels"), "X\t10\t10\t0\n");
}
```

</details>

## Install

```sh
git clone https://github.com/andyqioe/astral-planner ~/.claude/skills/fmplan
```

Then type `/fmplan` and your task.

## License

[MIT](LICENSE)
