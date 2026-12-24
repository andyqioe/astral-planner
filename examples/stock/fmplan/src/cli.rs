use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use crate::failure::Failure;

/// The lines of one order, sorted by SKU, with each SKU at most once.
pub type OrderLines = BTreeMap<String, i64>;

pub enum Command {
    RECEIVE { sku: String, quantity: i64 },
    RESERVE { order_id: String, lines: OrderLines },
    CONFIRM { order_id: String },
    CANCEL { order_id: String },
    LEVELS,
    ORDER { order_id: String },
    HISTORY { sku: String },
}

pub struct Invocation {
    pub db_path: PathBuf,
    pub fixed_now: Option<i64>,
    pub command: Command,
}

/// Turns the arguments after the program name into an Invocation. Does not touch the file.
pub fn parse_args(mut args: impl Iterator<Item = OsString>) -> Result<Invocation, Failure> {
    let mut db_path = None;
    let mut fixed_now = None;
    let mut words = Vec::new();

    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--db") => db_path = Some(PathBuf::from(_require_value(args.next())?)),
            Some("--now") => fixed_now = Some(_parse_clock(_require_value(args.next())?)?),
            _ => words.push(_decode_text(argument)?),
        }
    }

    Ok(Invocation {
        db_path: db_path.ok_or(Failure::BAD_USAGE)?,
        fixed_now,
        command: _parse_command(&words)?,
    })
}

fn _parse_command(words: &[String]) -> Result<Command, Failure> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["receive", sku, quantity] => Ok(Command::RECEIVE {
            sku: _parse_name(sku)?,
            quantity: _parse_quantity(quantity)?,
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
        _ => Err(Failure::BAD_USAGE),
    }
}

fn _parse_lines(texts: &[&str]) -> Result<OrderLines, Failure> {
    let mut lines = OrderLines::new();
    for text in texts {
        // The last `=` splits the line, so that a SKU can contain `=`.
        let (sku, quantity) = text.rsplit_once('=').ok_or(Failure::BAD_USAGE)?;
        let previous_quantity = lines.insert(_parse_name(sku)?, _parse_quantity(quantity)?);
        if previous_quantity.is_some() {
            return Err(Failure::DUPLICATE_SKU(sku.to_string()));
        }
    }
    Ok(lines)
}

/// Refuses an empty value too: SQLite opens a throwaway database for an empty path.
fn _require_value(value: Option<OsString>) -> Result<OsString, Failure> {
    value
        .filter(|text| !text.is_empty())
        .ok_or(Failure::BAD_USAGE)
}

fn _decode_text(argument: OsString) -> Result<String, Failure> {
    argument.into_string().map_err(|_| Failure::BAD_USAGE)
}

/// The `u32` range refuses negative values and values in milliseconds.
fn _parse_clock(value: OsString) -> Result<i64, Failure> {
    let text = _decode_text(value)?;
    match text.parse::<u32>() {
        Ok(epoch) => Ok(i64::from(epoch)),
        Err(_) => Err(Failure::BAD_CLOCK(text)),
    }
}

/// A tab or a line break in a name would corrupt the output.
fn _parse_name(text: &str) -> Result<String, Failure> {
    if text.is_empty() || text.contains(char::is_control) {
        return Err(Failure::BAD_NAME(text.to_string()));
    }
    Ok(text.to_string())
}

fn _parse_quantity(text: &str) -> Result<i64, Failure> {
    match text.parse::<i64>() {
        Ok(quantity) if quantity > 0 => Ok(quantity),
        _ => Err(Failure::BAD_QUANTITY(text.to_string())),
    }
}
