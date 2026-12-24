mod common;

use std::process::{Child, Output};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{TestShop, assert_refused, read_text};
use rusqlite::Connection;

const PROCESS_COUNT: usize = 50;

/// Waits for processes that all started before, and fails on every technical error.
fn collect_outputs(children: Vec<Child>) -> Vec<Output> {
    let mut outputs = Vec::new();
    for child in children {
        let output = child.wait_with_output().unwrap();
        let is_expected = matches!(output.status.code(), Some(0 | 1));
        let stderr = read_text(&output.stderr);
        assert!(is_expected, "{}: {stderr}", output.status);
        outputs.push(output);
    }
    outputs
}

fn count_successes(outputs: &[Output]) -> usize {
    outputs
        .iter()
        .filter(|output| output.status.success())
        .count()
}

/// Runs all commands at the same time.
fn run_together(shop: &TestShop, now: i64, commands: &[impl AsRef<str>]) -> Vec<Output> {
    let children = commands
        .iter()
        .map(|command| shop.start(now, command.as_ref()))
        .collect();
    collect_outputs(children)
}

#[test]
fn receives_create_file() {
    let shop = TestShop::create("receives_create_file");
    let commands = ["receive X 1"; PROCESS_COUNT];
    let outputs = run_together(&shop, 1000, &commands);
    assert_eq!(count_successes(&outputs), PROCESS_COUNT);
    assert_eq!(shop.succeed(1000, "levels"), "X\t50\t0\t50\n");
}

#[test]
fn reserves_never_oversell() {
    let shop = TestShop::create("reserves_never_oversell");
    shop.succeed(1000, "receive X 10");
    let commands: Vec<String> = (0..PROCESS_COUNT)
        .map(|index| format!("reserve O{index} X=1"))
        .collect();
    let outputs = run_together(&shop, 1000, &commands);
    assert_eq!(count_successes(&outputs), 10);
    for output in outputs.iter().filter(|output| !output.status.success()) {
        let stderr = read_text(&output.stderr);
        assert_eq!(stderr, "X: not enough stock, wanted 1, available 0\n");
    }
    assert_eq!(shop.succeed(1000, "levels"), "X\t10\t10\t0\n");
}

#[test]
fn opposite_lines_race() {
    let shop = TestShop::create("opposite_lines_race");
    shop.succeed(1000, "receive A 1");
    shop.succeed(1000, "receive B 1");
    let commands: Vec<String> = (0..PROCESS_COUNT / 2)
        .flat_map(|index| {
            [
                format!("reserve L{index} A=1 B=1"),
                format!("reserve R{index} B=1 A=1"),
            ]
        })
        .collect();
    let outputs = run_together(&shop, 1000, &commands);
    assert_eq!(count_successes(&outputs), 1);
    assert_eq!(shop.succeed(1000, "levels"), "A\t1\t1\t0\nB\t1\t1\t0\n");
}

#[test]
fn confirms_sell_once() {
    let shop = TestShop::create("confirms_sell_once");
    shop.succeed(1000, "receive X 5");
    shop.succeed(1000, "reserve O1 X=2");
    let commands = ["confirm O1"; PROCESS_COUNT];
    let outputs = run_together(&shop, 1001, &commands);
    assert_eq!(count_successes(&outputs), PROCESS_COUNT);
    assert_eq!(
        shop.succeed(1001, "history X"),
        "1000\treceived\t+5\t-\n1001\tconfirmed\t-2\tO1\n"
    );
}

#[test]
fn confirm_races_cancel() {
    let shop = TestShop::create("confirm_races_cancel");
    shop.succeed(1000, "receive X 5");
    shop.succeed(1000, "reserve O1 X=2");
    let commands = ["confirm O1", "cancel O1"].repeat(PROCESS_COUNT / 2);
    let outputs = run_together(&shop, 1001, &commands);

    let order = shop.succeed(1001, "order O1");
    let winner = match order.lines().next() {
        Some("confirmed") => "confirm O1",
        Some("cancelled") => "cancel O1",
        status => panic!("unexpected status {status:?}"),
    };
    for (command, output) in commands.iter().zip(&outputs) {
        assert_eq!(output.status.success(), *command == winner, "{command}");
    }
    shop.assert_consistent(1001);
}

/// A confirm that waits for the lock must use the time after the wait.
#[test]
fn clock_follows_lock() {
    let shop = TestShop::create("clock_follows_lock");
    let real_now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let held_at = i64::try_from(real_now.as_secs()).unwrap() - 897;
    shop.succeed(held_at, "receive X 1");
    shop.succeed(held_at, "reserve O1 X=1");

    let blocker = Connection::open(&shop.db_path).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let mut confirm = shop.start_unclocked("confirm O1");
    // The process must reach the lock before the hold expires, and then still wait.
    thread::sleep(Duration::from_secs(1));
    assert!(confirm.try_wait().unwrap().is_none());
    thread::sleep(Duration::from_secs(4));
    assert!(confirm.try_wait().unwrap().is_none());
    blocker.execute_batch("ROLLBACK").unwrap();

    let output = confirm.wait_with_output().unwrap();
    let lines = assert_refused(&output, "confirm O1", 1);
    assert_eq!(lines[0], "O1: cannot confirm, order is expired");
}

const SKUS: [&str; 3] = ["A", "B", "C"];
const ORDER_COUNT: usize = 20;
const ROUND_COUNT: usize = 8;

/// Picks a command so that each round uses all seven, on orders and SKUs that change each round.
fn build_load(round: usize, index: usize) -> String {
    let order_id = format!("O{}", (index * 3 + round) % ORDER_COUNT);
    let first_sku = SKUS[index % SKUS.len()];
    let second_sku = SKUS[(index + 1) % SKUS.len()];
    match index % 7 {
        0 => format!("receive {first_sku} 1"),
        1 => format!("reserve {order_id} {first_sku}=1 {second_sku}=2"),
        2 => format!("reserve {order_id} {first_sku}=1"),
        3 => format!("confirm {order_id}"),
        4 => format!("cancel {order_id}"),
        5 => format!("order {order_id}"),
        _ if index.is_multiple_of(2) => "levels".to_owned(),
        _ => format!("history {first_sku}"),
    }
}

#[test]
fn mixed_load_consistent() {
    let shop = TestShop::create("mixed_load_consistent");
    for sku in SKUS {
        shop.succeed(0, &format!("receive {sku} 3"));
    }
    for round in 0..ROUND_COUNT {
        let round_start = 1000 + 400 * i64::try_from(round).unwrap();
        // The clocks differ by up to 245 seconds, so older holds expire during a round,
        // and newer holds live long enough to be confirmed in the next one.
        let children = (0..PROCESS_COUNT)
            .zip((round_start..).step_by(5))
            .map(|(index, now)| shop.start(now, &build_load(round, index)))
            .collect();
        collect_outputs(children);
        shop.assert_consistent(round_start);
        shop.assert_consistent(round_start + 1000);
    }

    // The load must include real sales, or the checks above prove nothing.
    let histories = SKUS.map(|sku| shop.succeed(9000, &format!("history {sku}")));
    assert!(histories.concat().contains("confirmed"));
}
