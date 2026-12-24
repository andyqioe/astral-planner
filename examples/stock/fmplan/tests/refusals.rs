mod common;

use common::{Shop, finish, stock_command};

const BAD_QUANTITIES: [&str; 6] = ["0", "-1", "1.5", "x", "", "99999999999999999999"];

fn stocked_shop(name: &str) -> Shop {
    let shop = Shop::new(name);
    shop.run("receive A 5").accepted();
    shop
}

/// Checks that the command gives one line on stderr and changes no level.
#[track_caller]
fn assert_refused(shop: &Shop, arguments: &[&str], reason: &str) {
    let mut command = shop.command("");
    command.args(arguments);
    let stderr = finish(command.spawn().unwrap()).refused();
    assert_eq!(stderr, format!("{reason}\n"), "{arguments:?}");
    assert_eq!(shop.run("levels").accepted(), "A\t5\t0\t5\n");
}

#[test]
fn t14_bad_receive_quantity() {
    let shop = stocked_shop("t14_receive");
    for quantity in BAD_QUANTITIES {
        let reason = format!("bad quantity: {quantity}");
        assert_refused(&shop, &["receive", "A", quantity], &reason);
    }
    assert_refused(&shop, &["receive", "A", "1\n2"], "bad quantity: 1\\n2");
}

#[test]
fn t14_bad_reserve_quantity() {
    let shop = stocked_shop("t14_reserve_quantity");
    for quantity in BAD_QUANTITIES {
        let reason = format!("bad quantity: {quantity}");
        assert_refused(&shop, &["reserve", "O1", &format!("A={quantity}")], &reason);
    }
}

#[test]
fn t14_bad_reserve_lines() {
    let shop = stocked_shop("t14_reserve_lines");
    assert_refused(
        &shop,
        &["reserve", "O1", "A=1", "A=1"],
        "SKU given twice: A",
    );
    assert_refused(&shop, &["reserve", "O1", "A=1", "Z=1"], "unknown SKU: Z");
    assert_refused(&shop, &["reserve", "O1", "A"], "not SKU=QTY: A");

    let without_lines = finish(shop.command("reserve O1").spawn().unwrap()).refused();
    assert!(without_lines.starts_with("expected one of: "));
    assert_eq!(without_lines.lines().count(), 1);
}

#[test]
fn t14_unknown_sku() {
    let shop = stocked_shop("t14_unknown_sku");
    assert_refused(&shop, &["history", "Z"], "unknown SKU: Z");
}

#[test]
fn t14_unknown_order() {
    let shop = stocked_shop("t14_unknown_order");
    assert_refused(&shop, &["order", "O9"], "unknown order: O9");
    assert_refused(&shop, &["confirm", "O9"], "unknown order: O9");
    assert_refused(&shop, &["cancel", "O9"], "unknown order: O9");
}

#[test]
fn t14_bad_flags() {
    let shop = stocked_shop("t14_flags");
    let bad_now = "--now needs a whole number of at least 0";
    assert_refused(&shop, &["receive", "A", "1", "--now", "x"], bad_now);
    assert_refused(&shop, &["receive", "A", "1", "--now", "-1"], bad_now);
    assert_refused(
        &shop,
        &["receive", "A", "1", "--now"],
        "--now needs a value",
    );
    assert_refused(
        &shop,
        &["receive", "A", "1", "--db", "x"],
        "--db is given twice",
    );
}

#[test]
fn t14_bad_db() {
    let mut without_db = stock_command();
    without_db.args(["receive", "A", "1"]);
    let stderr = finish(without_db.spawn().unwrap()).refused();
    assert_eq!(stderr, "--db FILE is missing\n");

    let mut empty_db = stock_command();
    empty_db.args(["--db", "", "receive", "A", "1"]);
    let stderr = finish(empty_db.spawn().unwrap()).refused();
    assert_eq!(stderr, "--db needs a value\n");
}
