#![allow(non_camel_case_types, clippy::upper_case_acronyms)]

mod cli;
mod ledger;
mod refusal;

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Transaction, TransactionBehavior};

use cli::{Command, Request};
use ledger::{Level, Order, StockChange};
use refusal::Refusal;

fn main() -> ExitCode {
    let output = match _read_arguments().and_then(|request| _run_request(&request)) {
        Ok(output) => output,
        Err(refusal) => {
            eprintln!("{refusal}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(error) = io::stdout().write_all(output.as_bytes()) {
        eprintln!("cannot write the output: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn _read_arguments() -> Result<Request, Refusal> {
    let arguments = std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string())
        .collect::<Result<Vec<String>, _>>()
        .map_err(|_| Refusal::BAD_USAGE("an argument is not valid UTF-8".to_string()))?;
    cli::parse_request(arguments)
}

/// Runs one command in one write transaction and returns the text for stdout.
fn _run_request(request: &Request) -> Result<String, Refusal> {
    let mut connection = ledger::open_database(&request.db_path)?;
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Read the clock only after the lock: a hold can expire while this process waits.
    let now = request.now.unwrap_or_else(_read_clock);
    ledger::create_tables(&tx)?;
    let output = _run_command(&tx, &request.command, now)?;
    tx.commit()?;
    Ok(output)
}

fn _run_command(tx: &Transaction, command: &Command, now: i64) -> Result<String, Refusal> {
    match command {
        Command::RECEIVE { sku, quantity } => {
            ledger::receive_stock(tx, sku, *quantity, now)?;
            Ok(String::new())
        }
        Command::RESERVE { order_id, lines } => {
            ledger::reserve_order(tx, order_id, lines, now)?;
            Ok(String::new())
        }
        Command::CONFIRM { order_id } => {
            ledger::confirm_order(tx, order_id, now)?;
            Ok(String::new())
        }
        Command::CANCEL { order_id } => {
            ledger::cancel_order(tx, order_id, now)?;
            Ok(String::new())
        }
        Command::LEVELS => Ok(_format_levels(&ledger::load_levels(tx, now)?)),
        Command::ORDER { order_id } => Ok(_format_order(&ledger::load_order(tx, order_id, now)?)),
        Command::HISTORY { sku } => Ok(_format_history(&ledger::load_history(tx, sku)?)),
    }
}

fn _read_clock() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is before 1970");
    elapsed.as_secs() as i64
}

fn _format_levels(levels: &BTreeMap<String, Level>) -> String {
    levels
        .iter()
        .map(|(sku, level)| {
            let (on_hand, held) = (level.on_hand, level.held);
            format!("{sku}\t{on_hand}\t{held}\t{}\n", level.available())
        })
        .collect()
}

fn _format_order(order: &Order) -> String {
    let lines: String = order
        .lines
        .iter()
        .map(|(sku, quantity)| format!("{sku}\t{quantity}\n"))
        .collect();
    format!("{}\n{lines}", order.status)
}

fn _format_history(changes: &[StockChange]) -> String {
    changes.iter().map(_format_change).collect()
}

fn _format_change(stock_change: &StockChange) -> String {
    let (kind, order_id) = match &stock_change.order_id {
        Some(order_id) => ("confirmed", order_id.as_str()),
        None => ("received", "-"),
    };
    let (changed_at, change) = (stock_change.changed_at, stock_change.change);
    format!("{changed_at}\t{kind}\t{change:+}\t{order_id}\n")
}
