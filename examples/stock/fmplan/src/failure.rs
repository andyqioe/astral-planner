use std::fmt;

use crate::orders::OrderStatus;

/// One line of an order that wants more than the shop can give.
#[derive(Debug)]
pub struct Shortage {
    pub sku: String,
    pub wanted: i64,
    pub available: i64,
}

impl fmt::Display for Shortage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "not enough {}: wanted {}, available {}",
            self.sku, self.wanted, self.available
        )
    }
}

/// Every reason to refuse a command.
#[derive(Debug)]
pub enum Failure {
    BAD_USAGE,
    BAD_NAME(String),
    BAD_QUANTITY(String),
    BAD_CLOCK(String),
    DUPLICATE_SKU(String),
    UNKNOWN_SKU(String),
    UNKNOWN_ORDER(String),
    SHORT_STOCK(Vec<Shortage>),
    LINES_DIFFER {
        order_id: String,
    },
    WRONG_STATUS {
        order_id: String,
        status: OrderStatus,
    },
    DATABASE(rusqlite::Error),
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::BAD_USAGE => write!(
                formatter,
                "usage: stock --db FILE [--now EPOCH_SECONDS] receive SKU QTY | reserve ORDER SKU=QTY... | confirm ORDER | cancel ORDER | levels | order ORDER | history SKU"
            ),
            Failure::BAD_NAME(name) => write!(
                formatter,
                "bad name {name:?}: it must not be empty or contain control characters"
            ),
            Failure::BAD_QUANTITY(text) => write!(
                formatter,
                "bad quantity {text:?}: it must be a whole number above zero"
            ),
            Failure::BAD_CLOCK(text) => write!(
                formatter,
                "bad --now {text:?}: it must be seconds since 1970"
            ),
            Failure::DUPLICATE_SKU(sku) => write!(formatter, "SKU {sku} appears more than once"),
            Failure::UNKNOWN_SKU(sku) => write!(formatter, "unknown SKU {sku}"),
            Failure::UNKNOWN_ORDER(order_id) => write!(formatter, "unknown order {order_id}"),
            Failure::SHORT_STOCK(shortages) => {
                let messages: Vec<String> = shortages.iter().map(Shortage::to_string).collect();
                formatter.write_str(&messages.join("\n"))
            }
            Failure::LINES_DIFFER { order_id } => write!(
                formatter,
                "order {order_id} is already reserved with different lines"
            ),
            Failure::WRONG_STATUS { order_id, status } => {
                write!(formatter, "order {order_id} is {status}")
            }
            Failure::DATABASE(error) => write!(formatter, "database failure: {error}"),
        }
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Self {
        Failure::DATABASE(error)
    }
}
