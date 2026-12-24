mod common;

use common::Shop;

#[test]
fn t15_history_adds_up() {
    let shop = Shop::new("t15");
    shop.run_at(1000, "receive A 5").accepted();
    shop.run_at(1100, "reserve O1 A=2").accepted();
    shop.run_at(1200, "confirm O1").accepted();
    shop.run_at(1300, "receive A 1").accepted();
    shop.run_at(1400, "reserve O2 A=1").accepted();
    shop.run_at(1500, "cancel O2").accepted();

    assert_eq!(
        shop.run_at(1500, "history A").accepted(),
        "1000\treceived\t+5\t-\n1200\tconfirmed\t-2\tO1\n1300\treceived\t+1\t-\n"
    );
    assert_eq!(shop.run_at(1500, "levels").accepted(), "A\t4\t0\t4\n");
}

#[test]
fn t16_receipts_add_up() {
    let shop = Shop::new("t16");
    shop.run("receive b 1").accepted();
    shop.run("receive a 1").accepted();
    shop.run("receive a 2").accepted();

    assert_eq!(shop.run("levels").accepted(), "a\t3\t0\t3\nb\t1\t0\t1\n");
}
