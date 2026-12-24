CREATE TABLE skus (
    sku     TEXT PRIMARY KEY,
    on_hand INTEGER NOT NULL CHECK (on_hand >= 0)
) STRICT, WITHOUT ROWID;

-- An overdue hold can still be stored as 'held'. See orders.rs.
CREATE TABLE orders (
    order_id TEXT PRIMARY KEY,
    status   TEXT NOT NULL CHECK (status IN ('held', 'confirmed', 'cancelled', 'expired')),
    held_at  INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE INDEX held_orders ON orders (held_at) WHERE status = 'held';

CREATE TABLE order_lines (
    order_id TEXT NOT NULL REFERENCES orders (order_id),
    sku      TEXT NOT NULL REFERENCES skus (sku),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    PRIMARY KEY (order_id, sku)
) STRICT, WITHOUT ROWID;

CREATE TABLE stock_changes (
    change_id       INTEGER PRIMARY KEY,
    sku             TEXT NOT NULL REFERENCES skus (sku),
    changed_at      INTEGER NOT NULL,
    kind            TEXT NOT NULL CHECK (kind IN ('received', 'confirmed')),
    quantity_change INTEGER NOT NULL CHECK (quantity_change <> 0),
    order_id        TEXT REFERENCES orders (order_id),
    CHECK ((kind = 'received') = (order_id IS NULL)),
    UNIQUE (order_id, sku)
) STRICT;

CREATE INDEX changes_by_sku ON stock_changes (sku, change_id);

PRAGMA user_version = 1;
