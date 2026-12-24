mod common;

use common::Shop;

/// A shop with `A 5` and `B 5` on hand.
fn stocked_shop(name: &str) -> Shop {
    let shop = Shop::new(name);
    shop.run("receive A 5").accepted();
    shop.run("receive B 5").accepted();
    shop
}

#[test]
fn t06_all_or_nothing() {
    let shop = Shop::new("t06");
    shop.run("receive A 5").accepted();
    shop.run("receive B 1").accepted();
    shop.run("receive C 1").accepted();

    assert_eq!(
        shop.run("reserve O1 A=2 B=2 C=3").refused(),
        "short of B: wanted 2, available 1\nshort of C: wanted 3, available 1\n"
    );

    assert_eq!(
        shop.run("levels").accepted(),
        "A\t5\t0\t5\nB\t1\t0\t1\nC\t1\t0\t1\n"
    );
    assert_eq!(shop.run("order O1").refused(), "unknown order: O1\n");
}

#[test]
fn t07_expiry_second() {
    let shop = Shop::new("t07");
    shop.run("receive A 5").accepted();
    shop.run_at(1000, "reserve O1 A=5").accepted();

    assert_eq!(shop.run_at(1899, "order O1").accepted(), "held\nA\t5\n");
    assert_eq!(shop.run_at(1899, "levels").accepted(), "A\t5\t5\t0\n");
    assert_eq!(
        shop.run_at(1899, "reserve O2 A=1").refused(),
        "short of A: wanted 1, available 0\n"
    );

    assert_eq!(shop.run_at(1900, "order O1").accepted(), "expired\nA\t5\n");
    assert_eq!(shop.run_at(1900, "levels").accepted(), "A\t5\t0\t5\n");
    assert_eq!(
        shop.run_at(1900, "confirm O1").refused(),
        "cannot confirm order O1: it is expired\n"
    );
    shop.run_at(1900, "reserve O2 A=5").accepted();
}

#[test]
fn t08_repeat_keeps_hold() {
    let shop = stocked_shop("t08");
    shop.run_at(1000, "reserve O1 A=5 B=1").accepted();
    shop.run_at(1600, "reserve O1 B=1 A=5").accepted();

    let lines = "A\t5\nB\t1\n";
    assert_eq!(
        shop.run_at(1899, "order O1").accepted(),
        format!("held\n{lines}")
    );
    assert_eq!(
        shop.run_at(1900, "order O1").accepted(),
        format!("expired\n{lines}")
    );
}

#[test]
fn t09_changed_lines() {
    let shop = stocked_shop("t09");
    shop.run("reserve O1 A=2").accepted();
    let held_refusal = "order O1 is already held with different lines\n";
    assert_eq!(shop.run("reserve O1 A=3").refused(), held_refusal);
    assert_eq!(shop.run("reserve O1 A=2 B=1").refused(), held_refusal);

    shop.run("confirm O1").accepted();
    assert_eq!(
        shop.run("reserve O1 A=3").refused(),
        "order O1 is already confirmed with different lines\n"
    );
    shop.run("reserve O1 A=2").accepted();
    assert_eq!(shop.run("order O1").accepted(), "confirmed\nA\t2\n");
}

/// Checks that an order was held at 2000 with only this line.
#[track_caller]
fn assert_fresh_hold(shop: &Shop, order_id: &str, line: &str) {
    let command = format!("order {order_id}");
    for now in [2000, 2899] {
        assert_eq!(
            shop.run_at(now, &command).accepted(),
            format!("held\n{line}\n")
        );
    }
    assert_eq!(
        shop.run_at(2900, &command).accepted(),
        format!("expired\n{line}\n")
    );
}

#[test]
fn t10_expired_held_again() {
    let shop = stocked_shop("t10_expired");
    shop.run("reserve O1 A=2").accepted();
    shop.run_at(2000, "reserve O1 B=1").accepted();

    assert_fresh_hold(&shop, "O1", "B\t1");
}

#[test]
fn t10_cancelled_held_again() {
    let shop = stocked_shop("t10_cancelled");
    shop.run("reserve O2 A=2").accepted();
    shop.run("cancel O2").accepted();
    shop.run_at(2000, "reserve O2 B=2").accepted();

    assert_fresh_hold(&shop, "O2", "B\t2");
}

#[test]
fn t11_sale_is_final() {
    let shop = stocked_shop("t11");
    shop.run("reserve O1 B=1 A=2").accepted();
    shop.run_at(1100, "confirm O1").accepted();
    shop.run_at(5000, "confirm O1").accepted();
    assert_eq!(
        shop.run_at(5000, "cancel O1").refused(),
        "cannot cancel order O1: it is confirmed\n"
    );

    assert_eq!(
        shop.run_at(5000, "levels").accepted(),
        "A\t3\t0\t3\nB\t4\t0\t4\n"
    );
    assert_eq!(
        shop.run_at(5000, "order O1").accepted(),
        "confirmed\nA\t2\nB\t1\n"
    );
}

const UNTOUCHED_LEVELS: &str = "A\t5\t0\t5\nB\t5\t0\t5\n";

#[test]
fn t12_cancelled_hold() {
    let shop = stocked_shop("t12_held");
    shop.run("reserve O1 A=2").accepted();
    for _ in 0..2 {
        shop.run("cancel O1").accepted();
        assert_eq!(shop.run("order O1").accepted(), "cancelled\nA\t2\n");
    }

    assert_eq!(
        shop.run("confirm O1").refused(),
        "cannot confirm order O1: it is cancelled\n"
    );
    assert_eq!(shop.run("levels").accepted(), UNTOUCHED_LEVELS);
}

#[test]
fn t12_cancelled_after_expiry() {
    let shop = stocked_shop("t12_expired");
    shop.run("reserve O2 A=2").accepted();
    shop.run_at(1900, "cancel O2").accepted();
    assert_eq!(
        shop.run_at(1900, "order O2").accepted(),
        "cancelled\nA\t2\n"
    );

    assert_eq!(
        shop.run_at(1900, "confirm O2").refused(),
        "cannot confirm order O2: it is cancelled\n"
    );
    assert_eq!(shop.run_at(1900, "levels").accepted(), UNTOUCHED_LEVELS);
}

#[test]
fn t13_failed_confirm() {
    let shop = stocked_shop("t13");
    shop.run("reserve O1 A=1 B=1").accepted();
    shop.connect()
        .execute_batch(
            "
            CREATE TRIGGER fail_b BEFORE INSERT ON stock_changes WHEN NEW.sku = 'B'
            BEGIN SELECT RAISE(ABORT, 'forced failure'); END
            ",
        )
        .unwrap();

    assert_eq!(shop.run("confirm O1").refused(), "forced failure\n");
    assert_eq!(shop.run("levels").accepted(), "A\t5\t1\t4\nB\t5\t1\t4\n");
    assert_eq!(shop.run("order O1").accepted(), "held\nA\t1\nB\t1\n");

    shop.connect().execute_batch("DROP TRIGGER fail_b").unwrap();
    shop.run("confirm O1").accepted();
    assert_eq!(shop.run("levels").accepted(), "A\t4\t0\t4\nB\t4\t0\t4\n");
}
