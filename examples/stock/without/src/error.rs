use std::ffi::OsString;
use std::fmt;
use std::io;

use crate::cli::{CommandName, CommandOption};
use crate::orders::{OrderAction, OrderStatus, Shortage};

const EXIT_REFUSED: u8 = 1;
const EXIT_FAILED: u8 = 2;

#[derive(Debug)]
pub enum StockError {
    USAGE(UsageProblem),
    UNKNOWN_SKU(String),
    UNKNOWN_ORDER(String),
    STOCK_SHORT(Vec<Shortage>),
    STOCK_OVERFLOW(String),
    LINES_DIFFER(String),
    ORDER_CLOSED {
        order_id: String,
        status: OrderStatus,
        action: OrderAction,
    },
    DATABASE(rusqlite::Error),
    NEWER_SCHEMA,
    CLOCK,
    OUTPUT(io::Error),
}

#[derive(Debug)]
pub enum UsageProblem {
    MISSING_COMMAND,
    UNKNOWN_COMMAND(String),
    WRONG_ARGUMENTS(CommandName),
    MISSING_DB,
    MISSING_VALUE(CommandOption),
    REPEATED_OPTION(CommandOption),
    UNKNOWN_OPTION(String),
    NOT_UTF8(OsString),
    BAD_NAME(String),
    BAD_QUANTITY(String),
    BAD_TIME(String),
    BAD_LINE(String),
    DUPLICATE_SKU(String),
}

impl StockError {
    /// 1 means refused. 2 means a technical failure.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::USAGE(_)
            | Self::UNKNOWN_SKU(_)
            | Self::UNKNOWN_ORDER(_)
            | Self::STOCK_SHORT(_)
            | Self::STOCK_OVERFLOW(_)
            | Self::LINES_DIFFER(_)
            | Self::ORDER_CLOSED { .. } => EXIT_REFUSED,
            Self::DATABASE(_) | Self::NEWER_SCHEMA | Self::CLOCK | Self::OUTPUT(_) => EXIT_FAILED,
        }
    }
}

impl fmt::Display for StockError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::USAGE(problem) => write!(formatter, "{problem}"),
            Self::UNKNOWN_SKU(sku) => write!(formatter, "{sku}: unknown SKU"),
            Self::UNKNOWN_ORDER(order_id) => write!(formatter, "{order_id}: unknown order"),
            Self::STOCK_SHORT(shortages) => {
                let messages: Vec<String> = shortages.iter().map(Shortage::to_string).collect();
                write!(formatter, "{}", messages.join("\n"))
            }
            Self::LINES_DIFFER(order_id) => {
                write!(
                    formatter,
                    "{order_id}: order already exists with different lines"
                )
            }
            Self::ORDER_CLOSED {
                order_id,
                status,
                action,
            } => {
                let status_text = status.as_text();
                let action_text = action.as_text();
                write!(
                    formatter,
                    "{order_id}: cannot {action_text}, order is {status_text}"
                )
            }
            Self::STOCK_OVERFLOW(sku) => write!(formatter, "{sku}: on-hand count is too large"),
            Self::DATABASE(error) => write!(formatter, "database error: {error}"),
            Self::NEWER_SCHEMA => {
                write!(formatter, "a newer version of stock made this database")
            }
            Self::CLOCK => write!(formatter, "the system clock is not usable"),
            Self::OUTPUT(error) => write!(formatter, "cannot write the output: {error}"),
        }
    }
}

// Rejected text is printed with {:?}, so an embedded newline cannot make a second line.
impl fmt::Display for UsageProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::MISSING_COMMAND => write!(formatter, "missing command"),
            Self::UNKNOWN_COMMAND(text) => write!(formatter, "unknown command {text:?}"),
            Self::WRONG_ARGUMENTS(name) => {
                write!(formatter, "usage: stock --db FILE {}", name.usage())
            }
            Self::MISSING_DB => write!(formatter, "missing --db FILE"),
            Self::MISSING_VALUE(option) => {
                write!(formatter, "missing value for {}", option.as_text())
            }
            Self::REPEATED_OPTION(option) => {
                write!(formatter, "repeated option {}", option.as_text())
            }
            Self::UNKNOWN_OPTION(text) => write!(formatter, "unknown option {text:?}"),
            Self::NOT_UTF8(text) => write!(formatter, "argument is not UTF-8: {text:?}"),
            Self::BAD_NAME(text) => write!(formatter, "bad name {text:?}"),
            Self::BAD_QUANTITY(text) => {
                write!(
                    formatter,
                    "bad quantity {text:?}, expected a whole number above zero"
                )
            }
            Self::BAD_TIME(text) => write!(formatter, "bad time {text:?}, expected epoch seconds"),
            Self::BAD_LINE(text) => write!(formatter, "bad line {text:?}, expected SKU=QTY"),
            Self::DUPLICATE_SKU(sku) => write!(formatter, "duplicate SKU {sku:?}"),
        }
    }
}

impl std::error::Error for StockError {}

impl From<rusqlite::Error> for StockError {
    fn from(error: rusqlite::Error) -> Self {
        Self::DATABASE(error)
    }
}

impl From<UsageProblem> for StockError {
    fn from(problem: UsageProblem) -> Self {
        Self::USAGE(problem)
    }
}
