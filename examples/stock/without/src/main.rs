// The project style writes enum variants in UPPER_SNAKE_CASE.
#![allow(non_camel_case_types, clippy::upper_case_acronyms)]

mod args;
mod commands;
mod database;
mod error;
mod ledger;
mod orders;

use std::io::{self, Write};
use std::process::ExitCode;

use error::StockError;

fn main() -> ExitCode {
    let Err(error) = _run_process() else {
        return ExitCode::SUCCESS;
    };
    // Nothing more can be done if stderr is closed; the exit code still reports the failure.
    let _ = writeln!(io::stderr(), "{error}");
    ExitCode::FAILURE
}

fn _run_process() -> Result<(), StockError> {
    let request = args::parse_args(std::env::args_os().skip(1))?;
    let output = commands::run_request(&request)?;
    let mut stdout = io::stdout();
    stdout.write_all(output.as_bytes())?;
    stdout.flush()?;
    Ok(())
}
