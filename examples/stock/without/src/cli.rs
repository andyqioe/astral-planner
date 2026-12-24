use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::Access;
use crate::error::{StockError, UsageProblem};
use crate::inventory::NO_ORDER;
use crate::orders::OrderLines;

pub struct Request {
    pub db_path: PathBuf,
    pub clock: Clock,
    pub command: Command,
}

pub enum Command {
    RECEIVE { sku: String, quantity: i64 },
    RESERVE { order_id: String, lines: OrderLines },
    CONFIRM { order_id: String },
    CANCEL { order_id: String },
    LEVELS,
    ORDER { order_id: String },
    HISTORY { sku: String },
}

#[derive(Debug, Clone, Copy)]
pub enum CommandName {
    RECEIVE,
    RESERVE,
    CONFIRM,
    CANCEL,
    LEVELS,
    ORDER,
    HISTORY,
}

#[derive(Debug, Clone, Copy)]
pub enum CommandOption {
    DB,
    NOW,
}

pub struct Clock {
    fixed_seconds: Option<i64>,
}

impl Command {
    pub fn access(&self) -> Access {
        match self {
            Self::RECEIVE { .. }
            | Self::RESERVE { .. }
            | Self::CONFIRM { .. }
            | Self::CANCEL { .. } => Access::WRITE,
            Self::LEVELS | Self::ORDER { .. } | Self::HISTORY { .. } => Access::READ,
        }
    }
}

impl CommandName {
    pub fn usage(self) -> &'static str {
        match self {
            Self::RECEIVE => "receive SKU QTY",
            Self::RESERVE => "reserve ORDER SKU=QTY [SKU=QTY ...]",
            Self::CONFIRM => "confirm ORDER",
            Self::CANCEL => "cancel ORDER",
            Self::LEVELS => "levels",
            Self::ORDER => "order ORDER",
            Self::HISTORY => "history SKU",
        }
    }
}

impl CommandOption {
    pub fn as_text(self) -> &'static str {
        match self {
            Self::DB => "--db",
            Self::NOW => "--now",
        }
    }
}

impl Clock {
    pub fn read_seconds(&self) -> Result<i64, StockError> {
        if let Some(seconds) = self.fixed_seconds {
            return Ok(seconds);
        }
        let elapsed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| StockError::CLOCK)?;
        i64::try_from(elapsed.as_secs()).map_err(|_| StockError::CLOCK)
    }
}

pub fn parse_request(mut arguments: impl Iterator<Item = OsString>) -> Result<Request, StockError> {
    let mut db_value = None;
    let mut now_value = None;
    let mut positionals = Vec::new();
    while let Some(argument) = arguments.next() {
        let text = _parse_text(argument)?;
        if !text.starts_with("--") {
            positionals.push(text);
            continue;
        }
        let option = _parse_option(text)?;
        let value = arguments
            .next()
            .ok_or(UsageProblem::MISSING_VALUE(option))?;
        let option_value = match option {
            CommandOption::DB => &mut db_value,
            CommandOption::NOW => &mut now_value,
        };
        if option_value.replace(value).is_some() {
            return Err(UsageProblem::REPEATED_OPTION(option).into());
        }
    }

    // SQLite opens a temporary database for an empty path, so an empty path counts as missing.
    let db_path = db_value
        .filter(|path| !path.is_empty())
        .ok_or(UsageProblem::MISSING_DB)?;
    Ok(Request {
        db_path: PathBuf::from(db_path),
        clock: _parse_clock(now_value)?,
        command: _parse_command(&positionals)?,
    })
}

fn _parse_text(argument: OsString) -> Result<String, UsageProblem> {
    argument.into_string().map_err(UsageProblem::NOT_UTF8)
}

fn _parse_option(text: String) -> Result<CommandOption, UsageProblem> {
    match text.as_str() {
        "--db" => Ok(CommandOption::DB),
        "--now" => Ok(CommandOption::NOW),
        _ => Err(UsageProblem::UNKNOWN_OPTION(text)),
    }
}

fn _parse_clock(now_value: Option<OsString>) -> Result<Clock, UsageProblem> {
    let Some(value) = now_value else {
        return Ok(Clock {
            fixed_seconds: None,
        });
    };
    let text = _parse_text(value)?;
    let seconds = _parse_digits(&text).ok_or(UsageProblem::BAD_TIME(text))?;
    Ok(Clock {
        fixed_seconds: Some(seconds),
    })
}

fn _parse_command(positionals: &[String]) -> Result<Command, UsageProblem> {
    let Some((name_text, arguments)) = positionals.split_first() else {
        return Err(UsageProblem::MISSING_COMMAND);
    };
    let name = _parse_command_name(name_text)?;
    match name {
        CommandName::RECEIVE => {
            let [sku, quantity] = _expect_arguments(name, arguments)?;
            Ok(Command::RECEIVE {
                sku: _parse_name(sku)?,
                quantity: _parse_quantity(quantity)?,
            })
        }
        CommandName::RESERVE => {
            let Some((order_id, line_texts @ [_, ..])) = arguments.split_first() else {
                return Err(UsageProblem::WRONG_ARGUMENTS(name));
            };
            Ok(Command::RESERVE {
                order_id: _parse_order_id(order_id)?,
                lines: _parse_lines(line_texts)?,
            })
        }
        CommandName::CONFIRM => {
            let [order_id] = _expect_arguments(name, arguments)?;
            Ok(Command::CONFIRM {
                order_id: _parse_order_id(order_id)?,
            })
        }
        CommandName::CANCEL => {
            let [order_id] = _expect_arguments(name, arguments)?;
            Ok(Command::CANCEL {
                order_id: _parse_order_id(order_id)?,
            })
        }
        CommandName::LEVELS => {
            let [] = _expect_arguments(name, arguments)?;
            Ok(Command::LEVELS)
        }
        CommandName::ORDER => {
            let [order_id] = _expect_arguments(name, arguments)?;
            Ok(Command::ORDER {
                order_id: _parse_order_id(order_id)?,
            })
        }
        CommandName::HISTORY => {
            let [sku] = _expect_arguments(name, arguments)?;
            Ok(Command::HISTORY {
                sku: _parse_name(sku)?,
            })
        }
    }
}

fn _parse_command_name(text: &str) -> Result<CommandName, UsageProblem> {
    match text {
        "receive" => Ok(CommandName::RECEIVE),
        "reserve" => Ok(CommandName::RESERVE),
        "confirm" => Ok(CommandName::CONFIRM),
        "cancel" => Ok(CommandName::CANCEL),
        "levels" => Ok(CommandName::LEVELS),
        "order" => Ok(CommandName::ORDER),
        "history" => Ok(CommandName::HISTORY),
        _ => Err(UsageProblem::UNKNOWN_COMMAND(text.to_owned())),
    }
}

fn _expect_arguments<const COUNT: usize>(
    name: CommandName,
    arguments: &[String],
) -> Result<&[String; COUNT], UsageProblem> {
    arguments
        .try_into()
        .map_err(|_| UsageProblem::WRONG_ARGUMENTS(name))
}

fn _parse_lines(line_texts: &[String]) -> Result<OrderLines, UsageProblem> {
    let mut lines = OrderLines::new();
    for line_text in line_texts {
        // Split at the last `=`, so a SKU may contain `=`.
        let (sku_text, quantity_text) = line_text
            .rsplit_once('=')
            .ok_or_else(|| UsageProblem::BAD_LINE(line_text.clone()))?;
        let sku = _parse_name(sku_text)?;
        let quantity = _parse_quantity(quantity_text)?;
        if lines.insert(sku, quantity).is_some() {
            return Err(UsageProblem::DUPLICATE_SKU(sku_text.to_owned()));
        }
    }
    Ok(lines)
}

/// Refuses the text that `history` prints for "no order".
fn _parse_order_id(text: &str) -> Result<String, UsageProblem> {
    if text == NO_ORDER {
        return Err(UsageProblem::BAD_NAME(text.to_owned()));
    }
    _parse_name(text)
}

/// Refuses control characters, because a tab or a newline breaks the output format.
fn _parse_name(text: &str) -> Result<String, UsageProblem> {
    if text.is_empty() || text.contains(char::is_control) {
        return Err(UsageProblem::BAD_NAME(text.to_owned()));
    }
    Ok(text.to_owned())
}

fn _parse_quantity(text: &str) -> Result<i64, UsageProblem> {
    _parse_digits(text)
        .filter(|quantity| *quantity > 0)
        .ok_or_else(|| UsageProblem::BAD_QUANTITY(text.to_owned()))
}

/// Accepts ASCII digits only, because `i64::parse` also accepts a sign.
fn _parse_digits(text: &str) -> Option<i64> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}
