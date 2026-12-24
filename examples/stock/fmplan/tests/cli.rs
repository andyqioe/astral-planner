//! End-to-end tests: each one runs the real binary on a real file.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

struct Shop {
    db_path: PathBuf,
}

impl Shop {
    /// Gives a database path where no file exists yet.
    fn create(test_name: &str) -> Shop {
        let directory = Path::new(env!("CARGO_TARGET_TMPDIR"));
        let db_path = directory.join(format!("{test_name}.db"));
        let journal_path = directory.join(format!("{test_name}.db-journal"));
        for path in [&db_path, &journal_path] {
            let _ = fs::remove_file(path);
        }
        Shop { db_path }
    }

    /// Builds a command that uses the real clock.
    fn build_command(&self, words: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_stock"));
        command
            .arg("--db")
            .arg(&self.db_path)
            .args(words.split_whitespace());
        command
    }

    fn run_at(&self, now: i64, words: &str) -> Output {
        self.build_command(words)
            .args(["--now", &now.to_string()])
            .output()
            .unwrap()
    }

    /// Runs a command that must succeed, and returns its stdout.
    fn accept(&self, now: i64, words: &str) -> String {
        let output = self.run_at(now, words);
        assert!(output.status.success(), "{words}: {output:?}");
        assert_eq!(read_text(&output.stderr), "", "{words}");
        read_text(&output.stdout)
    }

    /// Runs a command that must be refused, and returns its stderr lines.
    fn refuse_lines(&self, now: i64, words: &str) -> Vec<String> {
        check_refusal(&self.run_at(now, words))
    }

    /// Runs a command that must be refused with one line, and returns the line.
    fn refuse(&self, now: i64, words: &str) -> String {
        let lines = self.refuse_lines(now, words);
        assert_eq!(lines.len(), 1, "{words}: {lines:?}");
        lines[0].clone()
    }

    /// Starts all commands while the test holds the write lock, so that they compete for it.
    fn race(&self, hold_time: Duration, mut commands: Vec<Command>) -> Vec<Output> {
        let blocker = Connection::open(&self.db_path).unwrap();
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
        let children: Vec<_> = commands
            .iter_mut()
            .map(|command| {
                command
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        thread::sleep(hold_time);
        blocker.execute_batch("ROLLBACK").unwrap();
        children
            .into_iter()
            .map(|child| child.wait_with_output().unwrap())
            .collect()
    }
}

fn read_text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Checks the exit code and the empty stdout of a refusal, and returns its stderr lines.
fn check_refusal(output: &Output) -> Vec<String> {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(read_text(&output.stdout), "");
    read_text(&output.stderr)
        .lines()
        .map(String::from)
        .collect()
}

// Step 1: receive, levels, history

#[test]
fn receives_under_contention() {
    let shop = Shop::create("receives_under_contention");
    let commands = (0..50)
        .map(|_| shop.build_command("receive W 1 --now 10"))
        .collect();

    // Longer than the 5 s lock wait that rusqlite sets by default.
    let outputs = shop.race(Duration::from_secs(6), commands);

    for output in &outputs {
        assert!(output.status.success(), "{output:?}");
        assert_eq!(read_text(&output.stderr), "");
    }
    assert_eq!(shop.accept(10, "levels"), "W\t50\t0\t50\n");
    assert_eq!(shop.accept(10, "history W").lines().count(), 50);
}

#[test]
fn shows_received_stock() {
    let shop = Shop::create("shows_received_stock");
    assert_eq!(shop.accept(10, "receive B 5"), "");
    shop.accept(20, "receive A 2");
    shop.accept(30, "receive B 1");

    assert_eq!(shop.accept(40, "levels"), "A\t2\t0\t2\nB\t6\t0\t6\n");
    assert_eq!(
        shop.accept(40, "history B"),
        "10\treceived\t+5\t-\n30\treceived\t+1\t-\n"
    );
}

#[test]
fn refuses_bad_input() {
    let shop = Shop::create("refuses_bad_input");
    shop.accept(10, "receive W 5");

    for quantity in [
        "0",
        "-1",
        "1.5",
        "abc",
        "99999999999999999999",
        "9223372036854775807",
    ] {
        shop.refuse(20, &format!("receive W {quantity}"));
    }
    shop.refuse(20, "history NOPE");
    shop.refuse(20, "restock W 5");

    assert_eq!(shop.accept(30, "levels"), "W\t5\t0\t5\n");
    assert_eq!(shop.accept(30, "history W"), "10\treceived\t+5\t-\n");
}

#[test]
fn refuses_corrupting_arguments() {
    let shop = Shop::create("refuses_corrupting_arguments");
    let refused_arguments: [&[&str]; 5] = [
        &["receive", "", "1"],
        &["receive", "two\nlines", "1"],
        &["receive", "W", "1\n2"],
        &["receive", "W", "1", "--now", "1700000000000"],
        &["receive", "W", "1", "--now"],
    ];

    for arguments in refused_arguments {
        let output = shop.build_command("").args(arguments).output().unwrap();
        assert_eq!(check_refusal(&output).len(), 1, "{arguments:?}");
    }
    assert_eq!(shop.accept(10, "levels"), "");
}

// Step 2: reserve, order

#[test]
fn reserves_last_items() {
    let shop = Shop::create("reserves_last_items");
    shop.accept(10, "receive W 10");
    let commands = (0..50)
        .map(|index| shop.build_command(&format!("reserve O{index} W=1 --now 20")))
        .collect();

    let outputs = shop.race(Duration::from_secs(1), commands);

    let (accepted, refused): (Vec<_>, Vec<_>) =
        outputs.iter().partition(|output| output.status.success());
    assert_eq!(accepted.len(), 10);
    for output in refused {
        assert_eq!(
            check_refusal(output),
            ["not enough W: wanted 1, available 0"]
        );
    }
    assert_eq!(shop.accept(20, "levels"), "W\t10\t10\t0\n");
}

#[test]
fn repeats_overlapping_reserves() {
    let shop = Shop::create("repeats_overlapping_reserves");
    shop.accept(10, "receive W 1");
    let commands = (0..20)
        .map(|_| shop.build_command("reserve O1 W=1 --now 20"))
        .collect();

    let outputs = shop.race(Duration::from_secs(1), commands);

    for output in &outputs {
        assert!(output.status.success(), "{output:?}");
    }
    assert_eq!(shop.accept(20, "levels"), "W\t1\t1\t0\n");
}

#[test]
fn reports_every_shortage() {
    let shop = Shop::create("reports_every_shortage");
    shop.accept(10, "receive A 5");
    shop.accept(10, "receive B 1");
    shop.accept(10, "receive C 1");

    assert_eq!(
        shop.refuse_lines(20, "reserve O1 A=1 B=2 C=3"),
        [
            "not enough B: wanted 2, available 1",
            "not enough C: wanted 3, available 1"
        ]
    );
    shop.refuse(20, "order O1");
    assert_eq!(
        shop.accept(20, "levels"),
        "A\t5\t0\t5\nB\t1\t0\t1\nC\t1\t0\t1\n"
    );
}

#[test]
fn expires_after_900_seconds() {
    let shop = Shop::create("expires_after_900_seconds");
    shop.accept(10, "receive W 1");
    shop.accept(1000, "reserve O1 W=1");

    shop.refuse(1899, "reserve O2 W=1");
    assert_eq!(shop.accept(1899, "order O1"), "held\nW\t1\n");
    shop.accept(1900, "reserve O2 W=1");
    assert_eq!(shop.accept(1900, "order O1"), "expired\nW\t1\n");
}

#[test]
fn repeats_same_reserve() {
    let shop = Shop::create("repeats_same_reserve");
    shop.accept(10, "receive A 1");
    shop.accept(10, "receive B 5");
    shop.accept(1000, "reserve O1 B=2 A=1");
    shop.accept(1500, "reserve O1 A=1 B=2");

    assert_eq!(shop.accept(1899, "order O1"), "held\nA\t1\nB\t2\n");
    assert_eq!(shop.accept(1900, "order O1"), "expired\nA\t1\nB\t2\n");
}

#[test]
fn refuses_changed_lines() {
    let shop = Shop::create("refuses_changed_lines");
    shop.accept(10, "receive W 5");
    shop.accept(10, "receive X 5");
    shop.accept(20, "reserve O1 W=1");

    shop.refuse(30, "reserve O1 W=2");
    shop.refuse(30, "reserve O1 W=1 X=1");
    assert_eq!(shop.accept(30, "order O1"), "held\nW\t1\n");
}

#[test]
fn replaces_expired_lines() {
    let shop = Shop::create("replaces_expired_lines");
    shop.accept(10, "receive W 5");
    shop.accept(10, "receive X 5");
    shop.accept(1000, "reserve O1 W=1 X=1");
    shop.accept(1900, "reserve O1 X=2");

    assert_eq!(shop.accept(1900, "order O1"), "held\nX\t2\n");
    assert_eq!(shop.accept(1900, "levels"), "W\t5\t0\t5\nX\t5\t2\t3\n");
}

#[test]
fn refuses_bad_lines() {
    let shop = Shop::create("refuses_bad_lines");
    shop.accept(10, "receive W 5");

    for lines in [
        "W=0",
        "W=-1",
        "W=",
        "W",
        "W=1 W=1",
        "NOPE=1",
        "W=1 NOPE=1",
        "",
    ] {
        shop.refuse(20, &format!("reserve O2 {lines}"));
    }
    shop.refuse(20, "order O2");
    assert_eq!(shop.accept(20, "levels"), "W\t5\t0\t5\n");
}

// Step 3: confirm

#[test]
fn refuses_late_confirm() {
    let shop = Shop::create("refuses_late_confirm");
    let current_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    shop.accept(10, "receive W 1");
    // The hold expires in 3 s, while the confirm waits for the lock.
    shop.accept(current_epoch - 897, "reserve O1 W=1");

    let outputs = shop.race(
        Duration::from_secs(5),
        vec![shop.build_command("confirm O1")],
    );

    assert_eq!(check_refusal(&outputs[0]), ["order O1 is expired"]);
    assert_eq!(shop.accept(current_epoch + 5, "levels"), "W\t1\t0\t1\n");
}

#[test]
fn rolls_back_sale() {
    let shop = Shop::create("rolls_back_sale");
    shop.accept(0, "receive A 5");
    shop.accept(0, "receive B 1");
    shop.accept(0, "reserve O1 A=2 B=1");
    shop.accept(900, "reserve O2 B=1");
    shop.accept(901, "confirm O2");

    // The clock went backward, so the hold looks live although O2 bought the stock.
    shop.refuse(899, "confirm O1");

    assert_eq!(shop.accept(901, "levels"), "A\t5\t0\t5\nB\t0\t0\t0\n");
    assert_eq!(shop.accept(901, "history A"), "0\treceived\t+5\t-\n");
    assert_eq!(shop.accept(899, "order O1"), "held\nA\t2\nB\t1\n");
}

#[test]
fn sells_once() {
    let shop = Shop::create("sells_once");
    shop.accept(10, "receive A 5");
    shop.accept(10, "receive B 3");
    shop.accept(100, "reserve O1 B=1 A=2");
    for now in [200, 300, 5000] {
        assert_eq!(shop.accept(now, "confirm O1"), "");
    }

    assert_eq!(shop.accept(300, "levels"), "A\t3\t0\t3\nB\t2\t0\t2\n");
    assert_eq!(
        shop.accept(5000, "history A"),
        "10\treceived\t+5\t-\n200\tconfirmed\t-2\tO1\n"
    );
    assert_eq!(shop.accept(5000, "order O1"), "confirmed\nA\t2\nB\t1\n");
}

#[test]
fn repeats_confirmed_reserve() {
    let shop = Shop::create("repeats_confirmed_reserve");
    shop.accept(10, "receive W 5");
    shop.accept(20, "reserve O1 W=1");
    shop.accept(30, "confirm O1");

    shop.accept(40, "reserve O1 W=1");
    shop.refuse(40, "reserve O1 W=2");
    assert_eq!(shop.accept(40, "order O1"), "confirmed\nW\t1\n");
    assert_eq!(shop.accept(40, "levels"), "W\t4\t0\t4\n");
}

#[test]
fn refuses_invalid_confirm() {
    let shop = Shop::create("refuses_invalid_confirm");
    shop.accept(10, "receive W 1");
    shop.accept(1000, "reserve O1 W=1");

    shop.refuse(1900, "confirm O1");
    shop.refuse(1900, "confirm NOPE");
    assert_eq!(shop.accept(1900, "levels"), "W\t1\t0\t1\n");
}

// Step 4: cancel

#[test]
fn cancels_hold() {
    let shop = Shop::create("cancels_hold");
    shop.accept(10, "receive W 1");
    shop.accept(1000, "reserve O1 W=1");
    assert_eq!(shop.accept(1010, "cancel O1"), "");
    shop.accept(1020, "cancel O1");
    shop.accept(1030, "reserve O2 W=1");

    assert_eq!(shop.accept(1030, "levels"), "W\t1\t1\t0\n");
    assert_eq!(shop.accept(1030, "history W"), "10\treceived\t+1\t-\n");
}

#[test]
fn cancels_expired_order() {
    let shop = Shop::create("cancels_expired_order");
    shop.accept(10, "receive W 1");
    shop.accept(1000, "reserve O1 W=1");
    shop.accept(1900, "cancel O1");

    assert_eq!(shop.accept(1900, "order O1"), "cancelled\nW\t1\n");
}

#[test]
fn reserves_cancelled_order() {
    let shop = Shop::create("reserves_cancelled_order");
    shop.accept(10, "receive W 1");
    shop.accept(1000, "reserve O1 W=1");
    shop.accept(1010, "cancel O1");

    shop.refuse(1020, "confirm O1");
    shop.accept(2000, "reserve O1 W=1");
    assert_eq!(shop.accept(2899, "order O1"), "held\nW\t1\n");
    assert_eq!(shop.accept(2900, "order O1"), "expired\nW\t1\n");
}

#[test]
fn refuses_invalid_cancel() {
    let shop = Shop::create("refuses_invalid_cancel");
    shop.accept(10, "receive W 5");
    shop.accept(20, "reserve O1 W=1");
    shop.accept(30, "confirm O1");

    shop.refuse(40, "cancel O1");
    shop.refuse(40, "cancel NOPE");
    assert_eq!(shop.accept(40, "order O1"), "confirmed\nW\t1\n");
    assert_eq!(shop.accept(40, "levels"), "W\t4\t0\t4\n");
}
