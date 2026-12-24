use std::fmt;

use crate::ledger::OrderStatus;

/// Why a command did nothing. `Display` gives the text for stderr.
#[derive(Debug)]
pub enum Refusal {
    BAD_USAGE(String),
    BAD_QUANTITY(String),
    REPEATED_SKU(String),
    UNKNOWN_SKU(String),
    UNKNOWN_ORDER(String),
    SHORT(Vec<Shortage>),
    LINES_DIFFER {
        order_id: String,
        status: OrderStatus,
    },
    NOT_CONFIRMABLE {
        order_id: String,
        status: OrderStatus,
    },
    NOT_CANCELLABLE {
        order_id: String,
    },
    DATABASE(rusqlite::Error),
}

#[derive(Debug)]
pub struct Shortage {
    pub sku: String,
    pub wanted: u32,
    pub available: i64,
}

impl fmt::Display for Shortage {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Shortage {
            sku,
            wanted,
            available,
        } = self;
        write!(f, "short of {sku}: wanted {wanted}, available {available}")
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Refusal::BAD_USAGE(problem) => write!(f, "{problem}"),
            // The escape keeps the message on one line, whatever the caller typed.
            Refusal::BAD_QUANTITY(text) => write!(f, "bad quantity: {}", text.escape_debug()),
            Refusal::REPEATED_SKU(sku) => write!(f, "SKU given twice: {sku}"),
            Refusal::UNKNOWN_SKU(sku) => write!(f, "unknown SKU: {sku}"),
            Refusal::UNKNOWN_ORDER(order_id) => write!(f, "unknown order: {order_id}"),
            Refusal::SHORT(shortages) => {
                let messages: Vec<String> = shortages.iter().map(Shortage::to_string).collect();
                write!(f, "{}", messages.join("\n"))
            }
            Refusal::LINES_DIFFER { order_id, status } => {
                write!(
                    f,
                    "order {order_id} is already {status} with different lines"
                )
            }
            Refusal::NOT_CONFIRMABLE { order_id, status } => {
                write!(f, "cannot confirm order {order_id}: it is {status}")
            }
            Refusal::NOT_CANCELLABLE { order_id } => {
                write!(f, "cannot cancel order {order_id}: it is confirmed")
            }
            Refusal::DATABASE(error) => write!(f, "{error}"),
        }
    }
}

impl From<rusqlite::Error> for Refusal {
    fn from(error: rusqlite::Error) -> Self {
        Refusal::DATABASE(error)
    }
}
