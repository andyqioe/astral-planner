//! The boundary for all text input. Later code uses only the types that this module builds.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::StockError;
use crate::orders::Line;

const DB_OPTION: &str = "--db";
const NOW_OPTION: &str = "--now";

pub struct Request {
    pub db_path: PathBuf,
    pub now_override: Option<i64>,
    pub command: Command,
}

pub enum Command {
    RECEIVE {
        sku: String,
        qty: i64,
    },
    /// The lines are sorted by SKU, and each SKU occurs once.
    RESERVE {
        order_id: String,
        lines: Vec<Line>,
    },
    CONFIRM {
        order_id: String,
    },
    CANCEL {
        order_id: String,
    },
    LEVELS,
    ORDER {
        order_id: String,
    },
    HISTORY {
        sku: String,
    },
}

pub fn parse_args(arguments: impl Iterator<Item = OsString>) -> Result<Request, StockError> {
    let texts = arguments
        .map(_decode_argument)
        .collect::<Result<Vec<String>, StockError>>()?;
    let mut texts = texts.into_iter();
    let mut db_text = None;
    let mut now_text = None;
    let mut positionals = Vec::new();

    while let Some(text) = texts.next() {
        match text.as_str() {
            DB_OPTION => _set_option(&mut db_text, DB_OPTION, texts.next())?,
            NOW_OPTION => _set_option(&mut now_text, NOW_OPTION, texts.next())?,
            unknown if unknown.starts_with("--") => return Err(StockError::UNKNOWN_OPTION(text)),
            _ => positionals.push(text),
        }
    }

    let command = _parse_command(&positionals)?;
    let now_override = now_text.as_deref().map(_parse_time).transpose()?;
    let db_path = PathBuf::from(db_text.ok_or(StockError::MISSING_DB)?);
    Ok(Request {
        db_path,
        now_override,
        command,
    })
}

fn _decode_argument(argument: OsString) -> Result<String, StockError> {
    argument.into_string().map_err(StockError::NOT_UTF8)
}

/// Refuses an empty value too: SQLite opens an empty path as a temporary database, so the stock
/// would disappear without an error.
fn _set_option(
    slot: &mut Option<String>,
    option: &'static str,
    value: Option<String>,
) -> Result<(), StockError> {
    if slot.is_some() {
        return Err(StockError::REPEATED_OPTION(option));
    }
    let has_value = value.as_ref().is_some_and(|text| !text.is_empty());
    if !has_value {
        return Err(StockError::MISSING_VALUE(option));
    }
    *slot = value;
    Ok(())
}

fn _parse_command(positionals: &[String]) -> Result<Command, StockError> {
    let words: Vec<&str> = positionals.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["receive", sku, qty] => Ok(Command::RECEIVE {
            sku: _parse_name(sku)?,
            qty: _parse_quantity(qty)?,
        }),
        ["reserve", order_id, lines @ ..] if !lines.is_empty() => Ok(Command::RESERVE {
            order_id: _parse_name(order_id)?,
            lines: _parse_lines(lines)?,
        }),
        ["confirm", order_id] => Ok(Command::CONFIRM {
            order_id: _parse_name(order_id)?,
        }),
        ["cancel", order_id] => Ok(Command::CANCEL {
            order_id: _parse_name(order_id)?,
        }),
        ["levels"] => Ok(Command::LEVELS),
        ["order", order_id] => Ok(Command::ORDER {
            order_id: _parse_name(order_id)?,
        }),
        ["history", sku] => Ok(Command::HISTORY {
            sku: _parse_name(sku)?,
        }),
        _ => Err(StockError::USAGE),
    }
}

/// Checks a SKU or an order id. A tab or a newline in a name would break the output format.
fn _parse_name(text: &str) -> Result<String, StockError> {
    let is_printable = !text.chars().any(char::is_control);
    if text.is_empty() || !is_printable {
        return Err(StockError::BAD_NAME(text.to_owned()));
    }
    Ok(text.to_owned())
}

fn _parse_lines(texts: &[&str]) -> Result<Vec<Line>, StockError> {
    let mut lines = texts
        .iter()
        .map(|text| _parse_line(text))
        .collect::<Result<Vec<Line>, StockError>>()?;
    lines.sort_by(|left, right| left.sku.cmp(&right.sku));

    let duplicate = lines.windows(2).find(|pair| pair[0].sku == pair[1].sku);
    if let Some(pair) = duplicate {
        return Err(StockError::DUPLICATE_SKU(pair[0].sku.clone()));
    }
    Ok(lines)
}

fn _parse_line(text: &str) -> Result<Line, StockError> {
    let (sku, qty) = text
        .rsplit_once('=')
        .ok_or_else(|| StockError::BAD_LINE(text.to_owned()))?;
    Ok(Line {
        sku: _parse_name(sku)?,
        qty: _parse_quantity(qty)?,
    })
}

fn _parse_quantity(text: &str) -> Result<i64, StockError> {
    _parse_digits(text)
        .filter(|qty| *qty > 0)
        .ok_or_else(|| StockError::BAD_QUANTITY(text.to_owned()))
}

fn _parse_time(text: &str) -> Result<i64, StockError> {
    _parse_digits(text).ok_or_else(|| StockError::BAD_TIME(text.to_owned()))
}

/// Accepts ASCII digits only, because `i64::from_str` also accepts a sign.
fn _parse_digits(text: &str) -> Option<i64> {
    let is_digits = text.bytes().all(|byte| byte.is_ascii_digit());
    if !is_digits {
        return None;
    }
    text.parse().ok()
}
