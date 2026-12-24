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

<sub>The judge preferred fmplan here. Known limit of that build: if the clock moves backwards, it can promise one item to two orders.</sub>

<details>
<summary><b>Reserve an order</b></summary>

**fmplan** - [`src/orders.rs`](examples/stock/fmplan/src/orders.rs)

```rust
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
```

**without** - [`src/commands.rs`](examples/stock/without/src/commands.rs)

```rust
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
```

</details>

<details>
<summary><b>Confirm an order</b></summary>

**fmplan** - [`src/orders.rs`](examples/stock/fmplan/src/orders.rs), [`src/stock.rs`](examples/stock/fmplan/src/stock.rs)

```rust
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
```

**without** - [`src/commands.rs`](examples/stock/without/src/commands.rs), [`src/ledger.rs`](examples/stock/without/src/ledger.rs)

```rust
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
```

</details>

<details>
<summary><b>Load an order</b></summary>

**fmplan** - [`src/orders.rs`](examples/stock/fmplan/src/orders.rs)

```rust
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
```

**without** - [`src/commands.rs`](examples/stock/without/src/commands.rs), [`src/orders.rs`](examples/stock/without/src/orders.rs)

```rust
fn _require_order(connection: &Connection, order_id: &str, now: i64) -> Result<Order, StockError> {
    find_order(connection, order_id, now)?
        .ok_or_else(|| StockError::UNKNOWN_ORDER(order_id.to_owned()))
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
```

</details>

<details>
<summary><b>Count the stock of a SKU</b></summary>

**fmplan** - [`src/stock.rs`](examples/stock/fmplan/src/stock.rs)

```rust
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
```

**without** - [`src/ledger.rs`](examples/stock/without/src/ledger.rs)

```rust
pub struct Level {
    pub on_hand: i64,
    pub held: i64,
}

impl Level {
    pub fn available(&self) -> i64 {
        self.on_hand - self.held
    }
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
```

</details>

<details>
<summary><b>Test: the last items</b></summary>

**fmplan** - [`tests/cli.rs`](examples/stock/fmplan/tests/cli.rs)

```rust
#[test]
fn reserves_last_items() {
    let shop = Shop::create("reserves_last_items");
    shop.accept(10, "receive W 10");
    let commands = (0..50)
        .map(|index| shop.build_command(&format!("reserve O{index} W=1 --now 20")))
        .collect();

    let outputs = shop.race(Duration::from_secs(1), commands);

    let (accepted, refused): (Vec<_>, Vec<_>) =
        outputs.iter().partition(|output| output.status.success());
    assert_eq!(accepted.len(), 10);
    for output in refused {
        assert_eq!(
            check_refusal(output),
            ["not enough W: wanted 1, available 0"]
        );
    }
    assert_eq!(shop.accept(20, "levels"), "W\t10\t10\t0\n");
}
```

**without** - [`tests/parallel_use.rs`](examples/stock/without/tests/parallel_use.rs)

```rust
#[test]
fn parallel_reserves_never_oversell() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "10"]);
    let commands: Vec<String> = (0..PROCESS_COUNT)
        .map(|index| format!("reserve O{index} A=1 --now 1000"))
        .collect();

    let outcomes = shop.run_parallel(&commands);
    let (accepted, refused): (Vec<Outcome>, Vec<Outcome>) = outcomes
        .into_iter()
        .partition(|outcome| outcome.code == Some(0));
    assert_eq!(accepted.len(), 10);
    for outcome in refused {
        outcome.assert_refused("short A: wanted 1, available 0");
    }
    assert_eq!(shop.read_at(1000, &["levels"]), "A\t10\t10\t0\n");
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
