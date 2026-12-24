//! Every reason for which a command can fail.

use std::ffi::OsString;
use std::fmt;
use std::io;

use crate::orders::{OrderStatus, Shortage};

const USAGE_LINE: &str = "usage: stock --db FILE [--now EPOCH_SECONDS] (receive SKU QTY | reserve ORDER SKU=QTY... | confirm ORDER | cancel ORDER | levels | order ORDER | history SKU)";

#[derive(Debug)]
pub enum StockError {
    USAGE,
    NOT_UTF8(OsString),
    UNKNOWN_OPTION(String),
    REPEATED_OPTION(&'static str),
    MISSING_VALUE(&'static str),
    MISSING_DB,
    BAD_NAME(String),
    BAD_LINE(String),
    BAD_QUANTITY(String),
    BAD_TIME(String),
    DUPLICATE_SKU(String),
    UNKNOWN_SKU(String),
    UNKNOWN_ORDER(String),
    LINES_DIFFER(String),
    CANNOT_CONFIRM {
        order_id: String,
        status: OrderStatus,
    },
    CANNOT_CANCEL {
        order_id: String,
    },
    SHORT(Vec<Shortage>),
    STOCK_OVERFLOW(String),
    BAD_CLOCK,
    NEWER_DATABASE,
    DATABASE(rusqlite::Error),
    OUTPUT(io::Error),
}

impl fmt::Display for StockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::USAGE => write!(formatter, "{USAGE_LINE}"),
            Self::NOT_UTF8(argument) => {
                write!(formatter, "argument {argument:?} is not valid UTF-8")
            }
            Self::UNKNOWN_OPTION(option) => write!(formatter, "unknown option {option:?}"),
            Self::REPEATED_OPTION(option) => {
                write!(formatter, "option {option} is given more than once")
            }
            Self::MISSING_VALUE(option) => write!(formatter, "option {option} needs a value"),
            Self::MISSING_DB => write!(formatter, "option --db FILE is missing"),
            Self::BAD_NAME(name) => write!(
                formatter,
                "bad SKU or order id {name:?}: it must not be empty or contain control characters"
            ),
            Self::BAD_LINE(line) => write!(formatter, "bad line {line:?}: write it as SKU=QTY"),
            Self::BAD_QUANTITY(qty) => write!(
                formatter,
                "bad quantity {qty:?}: it must be a whole number above zero"
            ),
            Self::BAD_TIME(time) => write!(
                formatter,
                "bad --now value {time:?}: it must be whole epoch seconds"
            ),
            Self::DUPLICATE_SKU(sku) => write!(formatter, "SKU {sku:?} is given more than once"),
            Self::UNKNOWN_SKU(sku) => write!(formatter, "unknown SKU {sku:?}"),
            Self::UNKNOWN_ORDER(order_id) => write!(formatter, "unknown order {order_id:?}"),
            Self::LINES_DIFFER(order_id) => write!(
                formatter,
                "order {order_id:?} already exists with different lines"
            ),
            Self::CANNOT_CONFIRM { order_id, status } => write!(
                formatter,
                "cannot confirm order {order_id:?}: it is {}",
                status.as_text()
            ),
            Self::CANNOT_CANCEL { order_id } => write!(
                formatter,
                "cannot cancel order {order_id:?}: it is confirmed"
            ),
            Self::SHORT(shortages) => _write_shortages(formatter, shortages),
            Self::STOCK_OVERFLOW(sku) => {
                write!(
                    formatter,
                    "the on-hand count of SKU {sku:?} would be too large"
                )
            }
            Self::BAD_CLOCK => write!(formatter, "the system clock is outside the valid range"),
            Self::NEWER_DATABASE => {
                write!(formatter, "a newer version of stock made this database")
            }
            Self::DATABASE(error) => write!(formatter, "database error: {error}"),
            Self::OUTPUT(error) => write!(formatter, "cannot write the output: {error}"),
        }
    }
}

/// Writes one line per short SKU, without a newline at the end.
fn _write_shortages(formatter: &mut fmt::Formatter<'_>, shortages: &[Shortage]) -> fmt::Result {
    let messages: Vec<String> = shortages.iter().map(_format_shortage).collect();
    write!(formatter, "{}", messages.join("\n"))
}

fn _format_shortage(shortage: &Shortage) -> String {
    let Shortage {
        sku,
        wanted,
        available,
    } = shortage;
    format!("short {sku}: wanted {wanted}, available {available}")
}

impl From<rusqlite::Error> for StockError {
    fn from(error: rusqlite::Error) -> Self {
        Self::DATABASE(error)
    }
}

impl From<io::Error> for StockError {
    fn from(error: io::Error) -> Self {
        Self::OUTPUT(error)
    }
}
