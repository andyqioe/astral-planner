mod common;

use common::{Outcome, TestShop};

const PROCESS_COUNT: usize = 50;

#[test]
fn parallel_receives_all_count() {
    let shop = TestShop::new();
    let commands = vec!["receive A 1 --now 1000".to_owned(); PROCESS_COUNT];
    for outcome in shop.run_parallel(&commands) {
        outcome.assert_success();
    }
    assert_eq!(shop.read_at(1000, &["levels"]), "A\t50\t0\t50\n");
    let history = shop.read_at(1000, &["history", "A"]);
    assert_eq!(history.lines().count(), PROCESS_COUNT);
}

#[test]
fn parallel_reserves_never_oversell() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "10"]);
    let commands: Vec<String> = (0..PROCESS_COUNT)
        .map(|index| format!("reserve O{index} A=1 --now 1000"))
        .collect();

    let outcomes = shop.run_parallel(&commands);
    let (accepted, refused): (Vec<Outcome>, Vec<Outcome>) = outcomes
        .into_iter()
        .partition(|outcome| outcome.code == Some(0));
    assert_eq!(accepted.len(), 10);
    for outcome in refused {
        outcome.assert_refused("short A: wanted 1, available 0");
    }
    assert_eq!(shop.read_at(1000, &["levels"]), "A\t10\t10\t0\n");
}

#[test]
fn parallel_repeats_hold_once() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "10"]);
    let commands = vec!["reserve O1 A=3 --now 1000".to_owned(); PROCESS_COUNT];
    for outcome in shop.run_parallel(&commands) {
        outcome.assert_success();
    }
    assert_eq!(shop.read_at(1000, &["levels"]), "A\t10\t3\t7\n");
}

#[test]
fn parallel_confirms_sell_once() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "10"]);
    shop.read_at(1000, &["reserve", "O1", "A=3"]);
    let commands = vec!["confirm O1 --now 1000".to_owned(); PROCESS_COUNT];
    for outcome in shop.run_parallel(&commands) {
        outcome.assert_success();
    }
    assert_eq!(
        shop.read_at(1000, &["history", "A"]),
        "1000\treceived\t+10\t-\n1000\tconfirmed\t-3\tO1\n"
    );
}

#[test]
fn parallel_mix_never_blocks() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "5"]);
    let commands: Vec<String> = (0..PROCESS_COUNT)
        .map(|index| match index % 4 {
            0 => "receive A 1 --now 1000".to_owned(),
            1 => format!("reserve O{index} A=2 --now 1000"),
            2 => "levels --now 1000".to_owned(),
            _ => "history A --now 1000".to_owned(),
        })
        .collect();

    for (command, outcome) in commands.iter().zip(shop.run_parallel(&commands)) {
        // Only a reserve can be refused here, and only because the stock is short.
        if command.starts_with("reserve") && outcome.code != Some(0) {
            outcome.assert_refused("short A");
            continue;
        }
        outcome.assert_success();
        if command.starts_with("levels") {
            assert_available(&outcome.stdout);
        }
    }
    assert_available(&shop.read_at(1000, &["levels"]));
}

#[track_caller]
fn assert_available(levels: &str) {
    let available = levels.trim_end().rsplit('\t').next().expect("a level row");
    let available: i64 = available.parse().expect("available is a number");
    assert!(available >= 0, "levels: {levels}");
}
