mod common;

use common::TestShop;

/// The order under test in the state table. It is always reserved with `A=2 B=1` at 1000.
const ORDER_ID: &str = "O1";
const HELD_ORDER: &str = "held\nA\t2\nB\t1\n";

/// While a hold from 1000 still counts.
const DURING_HOLD: i64 = 1500;
/// After a hold from 1000 ran out.
const AFTER_HOLD: i64 = 2000;

fn stocked_shop() -> TestShop {
    let shop = TestShop::new();
    shop.read_at(900, &["receive", "A", "10"]);
    shop.read_at(900, &["receive", "B", "5"]);
    shop
}

fn held_shop() -> TestShop {
    let shop = stocked_shop();
    shop.read_at(1000, &["reserve", ORDER_ID, "A=2", "B=1"]);
    shop
}

/// Everything that a user can see about the shop and `ORDER_ID` at one time.
fn read_state(shop: &TestShop, now: i64) -> [common::Outcome; 4] {
    [
        shop.run_at(now, &["levels"]),
        shop.run_at(now, &["order", ORDER_ID]),
        shop.run_at(now, &["history", "A"]),
        shop.run_at(now, &["history", "B"]),
    ]
}

#[track_caller]
fn assert_refused_unchanged(shop: &TestShop, now: i64, arguments: &[&str], reason: &str) {
    let state_before = read_state(shop, now);
    shop.run_at(now, arguments).assert_refused(reason);
    assert_eq!(read_state(shop, now), state_before);
}

#[track_caller]
fn assert_accepted_unchanged(shop: &TestShop, now: i64, arguments: &[&str]) {
    let state_before = read_state(shop, now);
    assert_eq!(shop.read_at(now, arguments), "");
    assert_eq!(read_state(shop, now), state_before);
}

#[track_caller]
fn assert_order(shop: &TestShop, now: i64, expected: &str) {
    assert_eq!(shop.read_at(now, &["order", ORDER_ID]), expected);
}

#[track_caller]
fn assert_levels(shop: &TestShop, now: i64, expected: &str) {
    assert_eq!(shop.read_at(now, &["levels"]), expected);
}

// State: none

#[test]
fn reserve_new_order() {
    let shop = held_shop();
    assert_order(&shop, 1000, HELD_ORDER);
    assert_levels(&shop, 1000, "A\t10\t2\t8\nB\t5\t1\t4\n");
}

#[test]
fn confirm_unknown_order() {
    let shop = stocked_shop();
    assert_refused_unchanged(&shop, 1000, &["confirm", ORDER_ID], "unknown order");
}

#[test]
fn cancel_unknown_order() {
    let shop = stocked_shop();
    assert_refused_unchanged(&shop, 1000, &["cancel", ORDER_ID], "unknown order");
}

// State: held

#[test]
fn reserve_held_same_lines() {
    let shop = held_shop();
    assert_accepted_unchanged(&shop, DURING_HOLD, &["reserve", ORDER_ID, "A=2", "B=1"]);
    // The repeat did not extend the hold.
    assert_order(&shop, 1899, HELD_ORDER);
    assert_order(&shop, 1900, "expired\nA\t2\nB\t1\n");
}

#[test]
fn reserve_held_reordered_lines() {
    let shop = held_shop();
    assert_accepted_unchanged(&shop, DURING_HOLD, &["reserve", ORDER_ID, "B=1", "A=2"]);
}

#[test]
fn reserve_held_without_spare_stock() {
    let shop = stocked_shop();
    shop.read_at(1000, &["reserve", ORDER_ID, "A=10"]);
    assert_accepted_unchanged(&shop, DURING_HOLD, &["reserve", ORDER_ID, "A=10"]);
}

#[test]
fn reserve_held_different_lines() {
    let shop = held_shop();
    for lines in [
        &["A=3", "B=1"][..],
        &["A=2"][..],
        &["A=2", "B=1", "C=1"][..],
    ] {
        let mut arguments = vec!["reserve", ORDER_ID];
        arguments.extend(lines);
        assert_refused_unchanged(&shop, DURING_HOLD, &arguments, "different lines");
    }
}

#[test]
fn confirm_held_order() {
    let shop = held_shop();
    shop.read_at(1899, &["confirm", ORDER_ID]);
    assert_order(&shop, AFTER_HOLD, "confirmed\nA\t2\nB\t1\n");
    assert_levels(&shop, AFTER_HOLD, "A\t8\t0\t8\nB\t4\t0\t4\n");
    assert_eq!(
        shop.read_at(AFTER_HOLD, &["history", "A"]),
        "900\treceived\t+10\t-\n1899\tconfirmed\t-2\tO1\n"
    );
}

#[test]
fn cancel_held_order() {
    let shop = held_shop();
    shop.read_at(DURING_HOLD, &["cancel", ORDER_ID]);
    assert_order(&shop, DURING_HOLD, "cancelled\nA\t2\nB\t1\n");
    assert_levels(&shop, DURING_HOLD, "A\t10\t0\t10\nB\t5\t0\t5\n");
}

// State: confirmed

fn confirmed_shop() -> TestShop {
    let shop = held_shop();
    shop.read_at(1100, &["confirm", ORDER_ID]);
    shop
}

#[test]
fn reserve_confirmed_same_lines() {
    let shop = confirmed_shop();
    for now in [DURING_HOLD, AFTER_HOLD] {
        assert_accepted_unchanged(&shop, now, &["reserve", ORDER_ID, "B=1", "A=2"]);
    }
}

#[test]
fn reserve_confirmed_different_lines() {
    let shop = confirmed_shop();
    for now in [DURING_HOLD, AFTER_HOLD] {
        assert_refused_unchanged(&shop, now, &["reserve", ORDER_ID, "A=1"], "different lines");
    }
}

#[test]
fn confirm_confirmed_order() {
    let shop = confirmed_shop();
    for now in [DURING_HOLD, AFTER_HOLD] {
        assert_accepted_unchanged(&shop, now, &["confirm", ORDER_ID]);
    }
}

#[test]
fn cancel_confirmed_order() {
    let shop = confirmed_shop();
    for now in [DURING_HOLD, AFTER_HOLD] {
        assert_refused_unchanged(&shop, now, &["cancel", ORDER_ID], "it is confirmed");
    }
}

// State: expired

#[test]
fn reserve_expired_same_lines() {
    let shop = held_shop();
    shop.read_at(AFTER_HOLD, &["reserve", ORDER_ID, "A=2", "B=1"]);
    assert_order(&shop, 2899, HELD_ORDER);
    assert_order(&shop, 2900, "expired\nA\t2\nB\t1\n");
}

#[test]
fn reserve_expired_different_lines() {
    let shop = held_shop();
    shop.read_at(AFTER_HOLD, &["reserve", ORDER_ID, "B=4"]);
    assert_order(&shop, AFTER_HOLD, "held\nB\t4\n");
    assert_levels(&shop, AFTER_HOLD, "A\t10\t0\t10\nB\t5\t4\t1\n");
}

#[test]
fn confirm_expired_order() {
    let shop = held_shop();
    assert_refused_unchanged(&shop, 1900, &["confirm", ORDER_ID], "it is expired");
}

#[test]
fn cancel_expired_order() {
    let shop = held_shop();
    shop.read_at(AFTER_HOLD, &["cancel", ORDER_ID]);
    assert_order(&shop, AFTER_HOLD, "cancelled\nA\t2\nB\t1\n");
    // An earlier clock does not bring the hold back.
    assert_levels(&shop, DURING_HOLD, "A\t10\t0\t10\nB\t5\t0\t5\n");
}

/// The other expired tests use a hold that no command has touched since it ran out.
#[test]
fn stored_expiry_has_same_rules() {
    let shop = held_shop();
    shop.read_at(AFTER_HOLD, &["reserve", "O2", "A=1"]);
    assert_order(&shop, AFTER_HOLD, "expired\nA\t2\nB\t1\n");
    assert_refused_unchanged(&shop, AFTER_HOLD, &["confirm", ORDER_ID], "it is expired");
    shop.read_at(AFTER_HOLD, &["cancel", ORDER_ID]);
    assert_order(&shop, AFTER_HOLD, "cancelled\nA\t2\nB\t1\n");
}

// State: cancelled

fn cancelled_shop() -> TestShop {
    let shop = held_shop();
    shop.read_at(1100, &["cancel", ORDER_ID]);
    shop
}

#[test]
fn reserve_cancelled_same_lines() {
    let shop = cancelled_shop();
    shop.read_at(DURING_HOLD, &["reserve", ORDER_ID, "A=2", "B=1"]);
    assert_order(&shop, 2399, HELD_ORDER);
    assert_order(&shop, 2400, "expired\nA\t2\nB\t1\n");
}

#[test]
fn reserve_cancelled_different_lines() {
    let shop = cancelled_shop();
    shop.read_at(DURING_HOLD, &["reserve", ORDER_ID, "B=5"]);
    assert_order(&shop, DURING_HOLD, "held\nB\t5\n");
    assert_levels(&shop, DURING_HOLD, "A\t10\t0\t10\nB\t5\t5\t0\n");
}

#[test]
fn confirm_cancelled_order() {
    let shop = cancelled_shop();
    assert_refused_unchanged(
        &shop,
        DURING_HOLD,
        &["confirm", ORDER_ID],
        "it is cancelled",
    );
}

#[test]
fn cancel_cancelled_order() {
    let shop = cancelled_shop();
    for now in [DURING_HOLD, AFTER_HOLD] {
        assert_accepted_unchanged(&shop, now, &["cancel", ORDER_ID]);
    }
}

// Hold time

#[test]
fn hold_ends_after_900_seconds() {
    let shop = held_shop();
    assert_order(&shop, 1899, HELD_ORDER);
    assert_levels(&shop, 1899, "A\t10\t2\t8\nB\t5\t1\t4\n");
    assert_order(&shop, 1900, "expired\nA\t2\nB\t1\n");
    assert_levels(&shop, 1900, "A\t10\t0\t10\nB\t5\t0\t5\n");
}

#[test]
fn expired_stock_can_be_held() {
    let shop = stocked_shop();
    shop.read_at(1000, &["reserve", "O1", "A=10"]);
    shop.run_at(1899, &["reserve", "O2", "A=10"])
        .assert_refused("short A: wanted 10, available 0");
    shop.read_at(1900, &["reserve", "O2", "A=10"]);
    assert_levels(&shop, 1900, "A\t10\t10\t0\nB\t5\t0\t5\n");
}

// Refused reserves

#[test]
fn shortage_holds_nothing() {
    let shop = stocked_shop();
    shop.read_at(900, &["receive", "C", "3"]);
    let levels_before = shop.read_at(1000, &["levels"]);

    let outcome = shop.run_at(1000, &["reserve", ORDER_ID, "C=4", "B=5", "A=11"]);
    assert_eq!(outcome.code, Some(1));
    assert_eq!(outcome.stdout, "");
    assert_eq!(
        outcome.stderr,
        "short A: wanted 11, available 10\nshort C: wanted 4, available 3\n"
    );
    assert_levels(&shop, 1000, &levels_before);
    shop.run_at(1000, &["order", ORDER_ID])
        .assert_refused("unknown order");
}

#[test]
fn shortage_keeps_expired_order() {
    let shop = held_shop();
    assert_refused_unchanged(&shop, AFTER_HOLD, &["reserve", ORDER_ID, "A=11"], "short A");
}

#[test]
fn bad_reserve_is_refused() {
    let shop = stocked_shop();
    let cases: [(&[&str], &str); 3] = [
        (&["reserve", ORDER_ID, "A=1", "A=1"], "more than once"),
        (&["reserve", ORDER_ID, "A=1", "X=1"], "unknown SKU \"X\""),
        // An unknown SKU takes priority over a shortage.
        (&["reserve", ORDER_ID, "A=99", "X=1"], "unknown SKU \"X\""),
    ];
    for (arguments, reason) in cases {
        assert_refused_unchanged(&shop, 1000, arguments, reason);
    }
}

#[test]
fn unknown_order_is_refused() {
    let shop = stocked_shop();
    assert_refused_unchanged(&shop, 1000, &["order", ORDER_ID], "unknown order");
}

// History

#[test]
fn history_adds_up() {
    let shop = stocked_shop();
    for (order_id, line) in [("O1", "A=2"), ("O2", "A=3"), ("O3", "A=1")] {
        shop.read_at(1000, &["reserve", order_id, line]);
        shop.read_at(1001, &["confirm", order_id]);
    }
    shop.read_at(1002, &["receive", "A", "4"]);

    let history = shop.read_at(1003, &["history", "A"]);
    let changes: Vec<i64> = history.lines().map(read_change).collect();
    assert_eq!(changes, [10, -2, -3, -1, 4]);
    assert_eq!(changes.iter().sum::<i64>(), 8);
    assert_levels(&shop, 1003, "A\t8\t0\t8\nB\t5\t0\t5\n");
}

#[test]
fn sold_out_sku_is_listed() {
    let shop = stocked_shop();
    shop.read_at(1000, &["reserve", ORDER_ID, "A=10"]);
    shop.read_at(1000, &["confirm", ORDER_ID]);
    assert_levels(&shop, 1000, "A\t0\t0\t0\nB\t5\t0\t5\n");
}

fn read_change(row: &str) -> i64 {
    let change = row.split('\t').nth(2).expect("a change column");
    change.parse().expect("the change is a number")
}
