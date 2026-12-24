mod common;

use common::{TestShop, assert_refused, build_command};

const BAD_QUANTITIES: [&str; 7] = ["0", "-1", "+1", "1.5", "abc", "", "99999999999999999999"];

#[test]
fn levels_are_sorted() {
    let shop = TestShop::create("levels_are_sorted");
    assert_eq!(shop.succeed(1000, "levels"), "");
    shop.succeed(1000, "receive B 2");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1001, "receive B 3");
    assert_eq!(shop.succeed(1001, "levels"), "A\t5\t0\t5\nB\t5\t0\t5\n");
}

#[test]
fn receive_refuses_quantities() {
    let shop = TestShop::create("receive_refuses_quantities");
    shop.succeed(1000, "receive A 5");
    for quantity in BAD_QUANTITIES {
        let lines = shop.refuse(1000, &format!("receive A {quantity}"), 1);
        assert!(lines[0].starts_with("bad quantity"), "{lines:?}");
    }
}

#[test]
fn receive_refuses_overflow() {
    let shop = TestShop::create("receive_refuses_overflow");
    shop.succeed(1000, &format!("receive A {}", i64::MAX));
    shop.refuse(1000, "receive A 1", 1);
}

#[test]
fn bad_arguments_refused() {
    let shop = TestShop::create("bad_arguments_refused");
    let commands = [
        "steal A 1",
        "receive A",
        "receive A 1 2",
        "levels A",
        "levels --force",
        "levels --now=5",
        "levels --now 5",
        "receive  1",
        "receive A\tB 1",
        "receive A\nB 1",
    ];
    for command in commands {
        shop.refuse(1000, command, 1);
    }
}

#[test]
fn bad_options_refused() {
    let shop = TestShop::create("bad_options_refused");
    let db_path = shop.db_path.to_str().unwrap();
    let argument_lists: [&[&str]; 9] = [
        &[],
        &["levels"],
        &["--db", db_path],
        &["--db", "", "levels"],
        &["levels", "--db"],
        &["--db", db_path, "--db", db_path, "levels"],
        &["--db", db_path, "levels", "--now", "-1"],
        &["--db", db_path, "levels", "--now", ""],
        &["--db", db_path, "levels", "--now", "1\n2"],
    ];
    for arguments in argument_lists {
        let output = build_command().args(arguments).output().unwrap();
        assert_refused(&output, &format!("{arguments:?}"), 1);
    }
    assert!(!shop.db_path.exists());
}

#[test]
fn options_go_anywhere() {
    let shop = TestShop::create("options_go_anywhere");
    let db_path = shop.db_path.to_str().unwrap();
    let argument_lists = [
        ["--now", "1000", "--db", db_path, "receive", "A", "1"],
        ["receive", "A", "1", "--now", "1000", "--db", db_path],
        ["receive", "--db", db_path, "A", "--now", "1000", "1"],
    ];
    for arguments in argument_lists {
        let output = build_command().args(arguments).output().unwrap();
        assert!(output.status.success(), "{arguments:?}");
    }
    assert_eq!(shop.succeed(1000, "levels"), "A\t3\t0\t3\n");
}

#[test]
fn reserve_holds_lines() {
    let shop = TestShop::create("reserve_holds_lines");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B=X 5");
    assert_eq!(shop.succeed(1000, "reserve O1 B=X=2 A=1"), "");
    assert_eq!(shop.succeed(1000, "order O1"), "held\nA\t1\nB=X\t2\n");
    assert_eq!(shop.succeed(1000, "levels"), "A\t5\t1\t4\nB=X\t5\t2\t3\n");
}

#[test]
fn shortage_holds_nothing() {
    let shop = TestShop::create("shortage_holds_nothing");
    for command in ["receive A 5", "receive B 1", "receive C 1"] {
        shop.succeed(1000, command);
    }
    let lines = shop.refuse(1000, "reserve O1 C=2 A=1 B=3", 2);
    assert_eq!(lines[0], "B: not enough stock, wanted 3, available 1");
    assert_eq!(lines[1], "C: not enough stock, wanted 2, available 1");
    shop.refuse(1000, "order O1", 1);
}

#[test]
fn hold_expires() {
    let shop = TestShop::create("hold_expires");
    shop.succeed(1000, "receive A 1");
    shop.succeed(1000, "reserve O1 A=1");
    assert_eq!(shop.succeed(1899, "levels"), "A\t1\t1\t0\n");
    shop.refuse(1899, "reserve O2 A=1", 1);
    assert_eq!(shop.succeed(1900, "levels"), "A\t1\t0\t1\n");
    assert_eq!(shop.succeed(1900, "order O1"), "expired\nA\t1\n");
    shop.refuse(1900, "confirm O1", 1);
    shop.succeed(1900, "reserve O2 A=1");
    shop.succeed(2799, "confirm O2");
    assert_eq!(shop.succeed(2799, "levels"), "A\t0\t0\t0\n");
}

#[test]
fn repeat_keeps_expiry() {
    let shop = TestShop::create("repeat_keeps_expiry");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B 5");
    shop.succeed(1000, "reserve O1 A=1 B=2");
    shop.succeed(1500, "reserve O1 B=2 A=1");
    assert_eq!(shop.succeed(1899, "order O1"), "held\nA\t1\nB\t2\n");
    assert_eq!(shop.succeed(1900, "order O1"), "expired\nA\t1\nB\t2\n");
}

#[test]
fn held_refuses_differences() {
    let shop = TestShop::create("held_refuses_differences");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B 5");
    shop.succeed(1000, "reserve O1 A=1 B=2");
    for lines in ["A=1", "A=1 B=3"] {
        shop.refuse(1000, &format!("reserve O1 {lines}"), 1);
    }
    assert_eq!(shop.succeed(1000, "order O1"), "held\nA\t1\nB\t2\n");
}

#[test]
fn expired_reserves_again() {
    let shop = TestShop::create("expired_reserves_again");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B 5");
    shop.succeed(1000, "reserve O1 A=1");
    shop.succeed(1900, "reserve O1 B=2");
    assert_eq!(shop.succeed(2799, "order O1"), "held\nB\t2\n");
    assert_eq!(shop.succeed(2800, "order O1"), "expired\nB\t2\n");
    shop.succeed(2800, "reserve O1 B=2");
    assert_eq!(shop.succeed(2800, "order O1"), "held\nB\t2\n");
}

#[test]
fn refusal_keeps_expired() {
    let shop = TestShop::create("refusal_keeps_expired");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "reserve O1 A=1");
    shop.refuse(1900, "reserve O1 A=6", 1);
    assert_eq!(shop.succeed(1900, "order O1"), "expired\nA\t1\n");
    // The refusal also does not store the expiry.
    assert_eq!(shop.succeed(1899, "order O1"), "held\nA\t1\n");
}

#[test]
fn reserve_refuses_input() {
    let shop = TestShop::create("reserve_refuses_input");
    shop.succeed(1000, "receive A 5");
    for quantity in BAD_QUANTITIES {
        let lines = shop.refuse(1000, &format!("reserve O1 A={quantity}"), 1);
        assert!(lines[0].starts_with("bad quantity"), "{lines:?}");
    }
    let commands = [
        "reserve O1",
        "reserve O1 A",
        "reserve O1 =1",
        "reserve O1 A=1 A=1",
        "reserve O1 A=9 Y=1 Z=1",
        "reserve - A=1",
        "reserve O\t1 A=1",
        "reserve O\n1 A=1",
        "order O1",
        "order",
        "confirm O1",
        "confirm",
        "cancel O1",
        "cancel O1 O2",
        "history Z",
        "history",
    ];
    for command in commands {
        shop.refuse(1000, command, 1);
    }
}

#[test]
fn history_adds_up() {
    let shop = TestShop::create("history_adds_up");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B 5");
    shop.succeed(1001, "reserve O1 B=1 A=2");
    assert_eq!(shop.succeed(1002, "confirm O1"), "");
    // The order of changes is the insertion order, also when the clock goes backwards.
    shop.succeed(900, "receive A 4");
    assert_eq!(
        shop.succeed(1002, "history A"),
        "1000\treceived\t+5\t-\n1002\tconfirmed\t-2\tO1\n900\treceived\t+4\t-\n"
    );
    assert_eq!(shop.succeed(1002, "levels"), "A\t7\t0\t7\nB\t4\t0\t4\n");
    shop.assert_consistent(1002);
}

#[test]
fn confirmed_order_repeats() {
    let shop = TestShop::create("confirmed_order_repeats");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B 5");
    shop.succeed(1000, "reserve O1 A=1 B=2");
    shop.succeed(1001, "confirm O1");
    let history = shop.succeed(1001, "history A");
    for now in [1001, 5000] {
        shop.succeed(now, "confirm O1");
        shop.succeed(now, "reserve O1 B=2 A=1");
        for command in ["reserve O1 A=1", "reserve O1 A=1 B=3", "cancel O1"] {
            shop.refuse(now, command, 1);
        }
        assert_eq!(shop.succeed(now, "order O1"), "confirmed\nA\t1\nB\t2\n");
        assert_eq!(shop.succeed(now, "levels"), "A\t4\t0\t4\nB\t3\t0\t3\n");
        assert_eq!(shop.succeed(now, "history A"), history);
    }
}

#[test]
fn cancel_releases_hold() {
    let shop = TestShop::create("cancel_releases_hold");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "receive B 5");
    shop.succeed(1000, "reserve O1 A=5");
    assert_eq!(shop.succeed(1001, "cancel O1"), "");
    shop.succeed(1002, "cancel O1");
    shop.refuse(1002, "confirm O1", 1);
    assert_eq!(shop.succeed(1002, "order O1"), "cancelled\nA\t5\n");
    assert_eq!(shop.succeed(1002, "levels"), "A\t5\t0\t5\nB\t5\t0\t5\n");

    shop.succeed(1500, "reserve O1 B=2");
    assert_eq!(shop.succeed(2399, "order O1"), "held\nB\t2\n");
    assert_eq!(shop.succeed(2400, "order O1"), "expired\nB\t2\n");
}

#[test]
fn cancelled_reserves_same() {
    let shop = TestShop::create("cancelled_reserves_same");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "reserve O1 A=1");
    shop.succeed(1001, "cancel O1");
    shop.succeed(1500, "reserve O1 A=1");
    assert_eq!(shop.succeed(2399, "order O1"), "held\nA\t1\n");
}

#[test]
fn expired_order_cancels() {
    let shop = TestShop::create("expired_order_cancels");
    shop.succeed(1000, "receive A 5");
    shop.succeed(1000, "reserve O1 A=1");
    shop.succeed(1900, "cancel O1");
    assert_eq!(shop.succeed(1900, "order O1"), "cancelled\nA\t1\n");
    shop.refuse(1900, "confirm O1", 1);
}

#[test]
fn backwards_clock_refused() {
    let shop = TestShop::create("backwards_clock_refused");
    shop.succeed(0, "receive X 1");
    shop.succeed(0, "reserve A X=1");
    shop.succeed(900, "reserve B X=1");
    shop.refuse(899, "confirm A", 1);
    shop.succeed(901, "confirm B");
    assert_eq!(shop.succeed(901, "levels"), "X\t0\t0\t0\n");
    shop.assert_consistent(901);
}
