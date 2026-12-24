//! Runs the real `stock` binary on a database file that belongs to one test.
#![allow(dead_code)] // Each test file uses a different part.

use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};

use rusqlite::Connection;

pub const DEFAULT_NOW: i64 = 1000;

pub struct Shop {
    pub db_path: PathBuf,
}

impl Shop {
    /// `name` must be unique among all tests, because it names the file.
    pub fn new(name: &str) -> Shop {
        let db_path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.db"));
        let journal_path = db_path.with_extension("db-journal");
        for old_path in [&db_path, &journal_path] {
            let _ = std::fs::remove_file(old_path);
        }
        Shop { db_path }
    }

    /// Runs a command, such as `reserve O1 A=2`, at `DEFAULT_NOW`.
    pub fn run(&self, words: &str) -> Finished {
        self.run_at(DEFAULT_NOW, words)
    }

    pub fn run_at(&self, now: i64, words: &str) -> Finished {
        let mut command = self.command(words);
        command.args(["--now", &now.to_string()]);
        finish(command.spawn().unwrap())
    }

    /// Uses the real clock.
    pub fn command(&self, words: &str) -> Command {
        let mut command = stock_command();
        command.arg("--db").arg(&self.db_path);
        command.args(words.split_whitespace());
        command
    }

    /// Starts every command before it waits for the first one.
    pub fn run_together(&self, commands: &[String]) -> Vec<Finished> {
        let children: Vec<Child> = commands
            .iter()
            .map(|words| {
                let mut command = self.command(words);
                command.args(["--now", &DEFAULT_NOW.to_string()]);
                command.spawn().unwrap()
            })
            .collect();
        children.into_iter().map(finish).collect()
    }

    pub fn connect(&self) -> Connection {
        Connection::open(&self.db_path).unwrap()
    }
}

/// The binary without any argument, with stdout and stderr piped.
pub fn stock_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_stock"));
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

pub fn finish(child: Child) -> Finished {
    Finished::from(child.wait_with_output().unwrap())
}

#[derive(Debug)]
pub struct Finished {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl From<Output> for Finished {
    fn from(output: Output) -> Finished {
        Finished {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

impl Finished {
    /// Checks that the command succeeded, and returns its stdout.
    #[track_caller]
    pub fn accepted(self) -> String {
        assert_eq!(self.code, Some(0), "{self:?}");
        assert_eq!(self.stderr, "");
        self.stdout
    }

    /// Checks that the command was refused, and returns its stderr.
    #[track_caller]
    pub fn refused(self) -> String {
        assert_eq!(self.code, Some(1), "{self:?}");
        assert_eq!(self.stdout, "");
        self.stderr
    }
}
