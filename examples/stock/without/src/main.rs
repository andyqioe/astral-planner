mod cli;
mod db;
mod error;
mod inventory;
mod orders;

use std::io::Write;
use std::process::ExitCode;

use rusqlite::Transaction;

use cli::Command;
use error::StockError;

fn main() -> ExitCode {
    let Err(error) = _run_request() else {
        return ExitCode::SUCCESS;
    };
    // The exit code still reports the failure when stderr is closed.
    let _ = writeln!(std::io::stderr(), "{error}");
    ExitCode::from(error.exit_code())
}

fn _run_request() -> Result<(), StockError> {
    let request = cli::parse_request(std::env::args_os().skip(1))?;
    let mut connection = db::open_database(&request.db_path)?;
    let transaction = db::begin_transaction(&mut connection, request.command.access())?;
    // Read the clock only after the lock: a time from before the wait can revive an expired hold.
    let now = request.clock.read_seconds()?;
    let output = _execute_command(&transaction, &request.command, now)?;
    transaction.commit()?;
    // Print only after commit: a blocked pipe must not keep the database locked.
    _print_output(&output)
}

/// Returns the text to print, which is empty for writing commands.
fn _execute_command(
    transaction: &Transaction,
    command: &Command,
    now: i64,
) -> Result<String, StockError> {
    match command {
        Command::RECEIVE { sku, quantity } => {
            inventory::receive_stock(transaction, sku, *quantity, now)?;
            Ok(String::new())
        }
        Command::RESERVE { order_id, lines } => {
            orders::reserve_order(transaction, order_id, lines, now)?;
            Ok(String::new())
        }
        Command::CONFIRM { order_id } => {
            orders::confirm_order(transaction, order_id, now)?;
            Ok(String::new())
        }
        Command::CANCEL { order_id } => {
            orders::cancel_order(transaction, order_id, now)?;
            Ok(String::new())
        }
        Command::LEVELS => inventory::show_levels(transaction, now),
        Command::ORDER { order_id } => orders::show_order(transaction, order_id, now),
        Command::HISTORY { sku } => inventory::show_history(transaction, sku),
    }
}

fn _print_output(output: &str) -> Result<(), StockError> {
    let mut stdout = std::io::stdout();
    stdout
        .write_all(output.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(StockError::OUTPUT)
}
