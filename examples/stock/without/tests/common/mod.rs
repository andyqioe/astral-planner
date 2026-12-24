//! Shared helpers that run the real `stock` binary on a temporary database.

// Each test file compiles this module separately and uses only a part of it.
#![allow(dead_code)]

use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};

use tempfile::TempDir;

#[derive(Debug, PartialEq)]
pub struct Outcome {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    #[track_caller]
    pub fn assert_success(&self) {
        assert_eq!(self.code, Some(0), "stderr: {}", self.stderr);
        assert_eq!(self.stderr, "");
    }

    /// Checks for exit code 1, empty stdout and exactly one stderr line that contains `reason`.
    #[track_caller]
    pub fn assert_refused(&self, reason: &str) {
        assert_eq!(self.code, Some(1), "stdout: {}", self.stdout);
        assert_eq!(self.stdout, "");
        assert_eq!(self.stderr.lines().count(), 1, "stderr: {}", self.stderr);
        assert!(self.stderr.contains(reason), "stderr: {}", self.stderr);
    }
}

pub struct TestShop {
    // Keeps the directory until the test ends.
    _directory: TempDir,
    pub db_path: PathBuf,
}

impl TestShop {
    /// The database file does not exist until the first command runs.
    pub fn new() -> Self {
        let directory = tempfile::tempdir().expect("create a temporary directory");
        let db_path = directory.path().join("stock.db");
        Self {
            _directory: directory,
            db_path,
        }
    }

    pub fn spawn(&self, arguments: &[&str]) -> Child {
        Command::new(env!("CARGO_BIN_EXE_stock"))
            .arg("--db")
            .arg(&self.db_path)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start stock")
    }

    pub fn run(&self, arguments: &[&str]) -> Outcome {
        wait_outcome(self.spawn(arguments))
    }

    pub fn run_at(&self, now: i64, arguments: &[&str]) -> Outcome {
        let now = now.to_string();
        let mut all_arguments = vec!["--now", now.as_str()];
        all_arguments.extend(arguments);
        self.run(&all_arguments)
    }

    /// Runs a command that must succeed, and returns its stdout.
    #[track_caller]
    pub fn read_at(&self, now: i64, arguments: &[&str]) -> String {
        let outcome = self.run_at(now, arguments);
        outcome.assert_success();
        outcome.stdout
    }

    /// Starts every process before it waits for any of them. Splits each command at spaces.
    pub fn run_parallel(&self, commands: &[String]) -> Vec<Outcome> {
        let children: Vec<Child> = commands
            .iter()
            .map(|command| self.spawn(&command.split(' ').collect::<Vec<&str>>()))
            .collect();
        children.into_iter().map(wait_outcome).collect()
    }
}

pub fn wait_outcome(child: Child) -> Outcome {
    let output: Output = child.wait_with_output().expect("wait for stock");
    Outcome {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        stderr: String::from_utf8(output.stderr).expect("stderr is UTF-8"),
    }
}
