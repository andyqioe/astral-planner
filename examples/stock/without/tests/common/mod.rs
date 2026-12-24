// Each test binary compiles this file and uses only some of the helpers.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};

/// One database file in its own directory, driven through the real binary.
///
/// Commands are written as one text and split at each space, so `"receive A "` has an empty quantity.
pub struct TestShop {
    pub db_path: PathBuf,
}

impl TestShop {
    /// Each test needs a unique name, because the name is the directory.
    pub fn create(test_name: &str) -> Self {
        let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test_name);
        if directory.exists() {
            fs::remove_dir_all(&directory).unwrap();
        }
        fs::create_dir_all(&directory).unwrap();
        Self {
            db_path: directory.join("stock.db"),
        }
    }

    /// Starts a command without a wait.
    pub fn start(&self, now: i64, command: &str) -> Child {
        self.start_unclocked(&format!("{command} --now {now}"))
    }

    /// Starts a command that uses the real clock.
    pub fn start_unclocked(&self, command: &str) -> Child {
        build_command()
            .arg("--db")
            .arg(&self.db_path)
            .args(command.split(' '))
            .spawn()
            .unwrap()
    }

    pub fn run(&self, now: i64, command: &str) -> Output {
        self.start(now, command).wait_with_output().unwrap()
    }

    /// Asserts success and returns stdout.
    pub fn succeed(&self, now: i64, command: &str) -> String {
        let output = self.run(now, command);
        let stderr = read_text(&output.stderr);
        assert_eq!(output.status.code(), Some(0), "{command:?}: {stderr}");
        assert_eq!(stderr, "", "{command:?}");
        read_text(&output.stdout)
    }

    /// Asserts a refusal that changes no level, and returns its stderr lines.
    pub fn refuse(&self, now: i64, command: &str, line_count: usize) -> Vec<String> {
        let levels_before = self.succeed(now, "levels");
        let output = self.run(now, command);
        let lines = assert_refused(&output, command, line_count);
        assert_eq!(self.succeed(now, "levels"), levels_before, "{command:?}");
        lines
    }

    /// Asserts that each history adds up to on hand, and that no SKU is oversold.
    pub fn assert_consistent(&self, now: i64) {
        for level in self.succeed(now, "levels").lines() {
            self._check_level(now, level);
        }
    }

    fn _check_level(&self, now: i64, level: &str) {
        let columns: Vec<&str> = level.split('\t').collect();
        let sku = columns[0];
        let on_hand: i64 = columns[1].parse().unwrap();
        let held: i64 = columns[2].parse().unwrap();
        let available: i64 = columns[3].parse().unwrap();
        assert_eq!(available, on_hand - held, "{level:?}");
        assert!(available >= 0, "{level:?}");

        let history = self.succeed(now, &format!("history {sku}"));
        let change_total: i64 = history.lines().map(read_change).sum();
        assert_eq!(change_total, on_hand, "{sku}: {history}");
    }
}

fn read_change(history_line: &str) -> i64 {
    let change = history_line.split('\t').nth(2).unwrap();
    change.parse().unwrap()
}

/// The binary with no arguments and with captured output.
pub fn build_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_stock"));
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

pub fn assert_refused(output: &Output, command: &str, line_count: usize) -> Vec<String> {
    let stderr = read_text(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{command:?}: {stderr}");
    assert_eq!(read_text(&output.stdout), "", "{command:?}");
    let lines: Vec<String> = stderr.lines().map(str::to_owned).collect();
    assert_eq!(lines.len(), line_count, "{command:?}: {stderr}");
    lines
}

pub fn read_text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}
