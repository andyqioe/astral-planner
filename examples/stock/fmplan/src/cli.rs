use std::num::NonZeroU32;
use std::path::PathBuf;

use crate::ledger::OrderLines;
use crate::refusal::Refusal;

const COMMAND_USAGE: &str = "expected one of: receive SKU QTY, \
    reserve ORDER SKU=QTY [SKU=QTY ...], confirm ORDER, cancel ORDER, levels, order ORDER, history SKU";

pub struct Request {
    pub db_path: PathBuf,
    pub now: Option<i64>,
    pub command: Command,
}

pub enum Command {
    RECEIVE { sku: String, quantity: u32 },
    RESERVE { order_id: String, lines: OrderLines },
    CONFIRM { order_id: String },
    CANCEL { order_id: String },
    LEVELS,
    ORDER { order_id: String },
    HISTORY { sku: String },
}

/// Parses the arguments without the program name. Does not touch the database.
pub fn parse_request(arguments: Vec<String>) -> Result<Request, Refusal> {
    let mut words = arguments;
    let db_text = _take_flag(&mut words, "--db")?;
    let now_text = _take_flag(&mut words, "--now")?;

    let db_path = db_text.ok_or_else(|| _bad_usage("--db FILE is missing"))?;
    let now = now_text.map(|text| _parse_now(&text)).transpose()?;
    Ok(Request {
        db_path: PathBuf::from(db_path),
        now,
        command: _parse_command(&words)?,
    })
}

/// Removes `flag` and its value from any position in `words`.
fn _take_flag(words: &mut Vec<String>, flag: &str) -> Result<Option<String>, Refusal> {
    let Some(position) = words.iter().position(|word| word == flag) else {
        return Ok(None);
    };
    words.remove(position);
    // SQLite opens a throwaway database for an empty path, so an empty value is refused too.
    let has_value = words.get(position).is_some_and(|value| !value.is_empty());
    if !has_value {
        return Err(_bad_usage(&format!("{flag} needs a value")));
    }
    let value = words.remove(position);
    if words.iter().any(|word| word == flag) {
        return Err(_bad_usage(&format!("{flag} is given twice")));
    }
    Ok(Some(value))
}

fn _parse_now(text: &str) -> Result<i64, Refusal> {
    text.parse()
        .ok()
        .filter(|now| *now >= 0)
        .ok_or_else(|| _bad_usage("--now needs a whole number of at least 0"))
}

fn _parse_command(words: &[String]) -> Result<Command, Refusal> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["receive", sku, quantity] => Ok(Command::RECEIVE {
            sku: sku.to_string(),
            quantity: _parse_quantity(quantity)?,
        }),
        ["reserve", order_id, first_line, more_lines @ ..] => Ok(Command::RESERVE {
            order_id: order_id.to_string(),
            lines: _parse_lines(first_line, more_lines)?,
        }),
        ["confirm", order_id] => Ok(Command::CONFIRM {
            order_id: order_id.to_string(),
        }),
        ["cancel", order_id] => Ok(Command::CANCEL {
            order_id: order_id.to_string(),
        }),
        ["levels"] => Ok(Command::LEVELS),
        ["order", order_id] => Ok(Command::ORDER {
            order_id: order_id.to_string(),
        }),
        ["history", sku] => Ok(Command::HISTORY {
            sku: sku.to_string(),
        }),
        _ => Err(_bad_usage(COMMAND_USAGE)),
    }
}

fn _parse_lines(first_line: &str, more_lines: &[&str]) -> Result<OrderLines, Refusal> {
    let mut lines = OrderLines::new();
    for line in std::iter::once(&first_line).chain(more_lines) {
        let (sku, quantity) = line
            .rsplit_once('=')
            .ok_or_else(|| _bad_usage(&format!("not SKU=QTY: {}", line.escape_debug())))?;
        let previous = lines.insert(sku.to_string(), _parse_quantity(quantity)?);
        if previous.is_some() {
            return Err(Refusal::REPEATED_SKU(sku.to_string()));
        }
    }
    Ok(lines)
}

fn _parse_quantity(text: &str) -> Result<u32, Refusal> {
    text.parse::<NonZeroU32>()
        .map(NonZeroU32::get)
        .map_err(|_| Refusal::BAD_QUANTITY(text.to_string()))
}

fn _bad_usage(problem: &str) -> Refusal {
    Refusal::BAD_USAGE(problem.to_string())
}
