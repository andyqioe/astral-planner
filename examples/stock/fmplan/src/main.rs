// The owner's engineering guide asks for UPPER_SNAKE_CASE enum members.
#![allow(non_camel_case_types, clippy::upper_case_acronyms)]

mod cli;
mod db;
mod failure;
mod orders;
mod stock;

use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Transaction;

use cli::Command;
use failure::Failure;
use orders::Order;
use stock::{StockChange, StockLevel};

fn main() -> ExitCode {
    match _run_process() {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("{failure}");
            ExitCode::FAILURE
        }
    }
}

fn _run_process() -> Result<(), Failure> {
    let invocation = cli::parse_args(std::env::args_os().skip(1))?;
    let mut connection = db::open_connection(&invocation.db_path)?;
    let transaction = db::begin_exclusive(&mut connection)?;
    // Read the clock after the lock: a hold can expire while this process waits.
    let now = invocation.fixed_now.unwrap_or_else(_read_clock);
    let output = _run_command(&transaction, now, &invocation.command)?;
    transaction.commit()?;
    print!("{output}");
    Ok(())
}

fn _read_clock() -> i64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the system clock is before 1970");
    elapsed.as_secs() as i64
}

/// Runs one command and returns the text for stdout.
fn _run_command(transaction: &Transaction, now: i64, command: &Command) -> Result<String, Failure> {
    match command {
        Command::RECEIVE { sku, quantity } => {
            stock::receive_stock(transaction, now, sku, *quantity)?;
            Ok(String::new())
        }
        Command::RESERVE { order_id, lines } => {
            orders::reserve_order(transaction, now, order_id, lines)?;
            Ok(String::new())
        }
        Command::CONFIRM { order_id } => {
            orders::confirm_order(transaction, now, order_id)?;
            Ok(String::new())
        }
        Command::CANCEL { order_id } => {
            orders::cancel_order(transaction, now, order_id)?;
            Ok(String::new())
        }
        Command::LEVELS => {
            let levels = stock::list_levels(transaction, now)?;
            Ok(levels.iter().map(_format_level).collect())
        }
        Command::ORDER { order_id } => {
            let order = orders::load_order(transaction, now, order_id)?;
            Ok(_format_order(&order))
        }
        Command::HISTORY { sku } => {
            let changes = stock::list_changes(transaction, sku)?;
            Ok(changes.iter().map(_format_change).collect())
        }
    }
}

fn _format_level(level: &StockLevel) -> String {
    let available = level.available();
    format!(
        "{}\t{}\t{}\t{available}\n",
        level.sku, level.on_hand, level.held
    )
}

fn _format_order(order: &Order) -> String {
    let lines: String = order
        .lines
        .iter()
        .map(|(sku, quantity)| format!("{sku}\t{quantity}\n"))
        .collect();
    format!("{}\n{lines}", order.status)
}

fn _format_change(change: &StockChange) -> String {
    let (kind, order_id) = match &change.order_id {
        Some(order_id) => ("confirmed", order_id.as_str()),
        None => ("received", "-"),
    };
    format!(
        "{}\t{kind}\t{:+}\t{order_id}\n",
        change.epoch, change.change
    )
}
