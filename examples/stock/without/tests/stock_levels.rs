mod common;

use common::TestShop;

#[test]
fn receive_adds_stock() {
    let shop = TestShop::new();
    assert_eq!(shop.read_at(1000, &["receive", "A", "5"]), "");
    assert_eq!(shop.read_at(1001, &["receive", "A", "7"]), "");

    assert_eq!(shop.read_at(1002, &["levels"]), "A\t12\t0\t12\n");
    assert_eq!(
        shop.read_at(1002, &["history", "A"]),
        "1000\treceived\t+5\t-\n1001\treceived\t+7\t-\n"
    );
}

#[test]
fn levels_sorts_skus() {
    let shop = TestShop::new();
    for sku in ["b", "C", "a=1", "B 2"] {
        shop.read_at(1000, &["receive", sku, "1"]);
    }
    assert_eq!(
        shop.read_at(1000, &["levels"]),
        "B 2\t1\t0\t1\nC\t1\t0\t1\na=1\t1\t0\t1\nb\t1\t0\t1\n"
    );
}

#[test]
fn levels_of_new_file() {
    let shop = TestShop::new();
    assert_eq!(shop.read_at(1000, &["levels"]), "");
}

#[test]
fn receive_refuses_bad_quantity() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "5"]);
    let bad_quantities = [
        "0",
        "-1",
        "+5",
        "1.5",
        "abc",
        "",
        "99999999999999999999",
        "1\n2",
    ];
    for qty in bad_quantities {
        shop.run_at(1001, &["receive", "A", qty])
            .assert_refused("bad quantity");
    }
    assert_eq!(shop.read_at(1002, &["levels"]), "A\t5\t0\t5\n");
}

#[test]
fn receive_refuses_overflow() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "A", "9223372036854775807"]);
    shop.run_at(1001, &["receive", "A", "1"])
        .assert_refused("too large");
    assert_eq!(
        shop.read_at(1002, &["levels"]),
        "A\t9223372036854775807\t0\t9223372036854775807\n"
    );
}

#[test]
fn history_refuses_unknown_sku() {
    let shop = TestShop::new();
    shop.run_at(1000, &["history", "A"])
        .assert_refused("unknown SKU");
}

#[test]
fn now_works_in_both_places() {
    let shop = TestShop::new();
    shop.run(&["--now", "0", "receive", "A", "1"])
        .assert_success();
    shop.run(&["receive", "A", "1", "--now", "20"])
        .assert_success();
    assert_eq!(
        shop.read_at(30, &["history", "A"]),
        "0\treceived\t+1\t-\n20\treceived\t+1\t-\n"
    );
}

#[test]
fn bad_arguments_are_refused() {
    let shop = TestShop::new();
    let cases: [(&[&str], &str); 17] = [
        (&[], "usage:"),
        (&["sell", "A"], "usage:"),
        (&["receive", "A"], "usage:"),
        (&["levels", "A"], "usage:"),
        (&["reserve", "O1"], "usage:"),
        (&["levels", "--verbose"], "unknown option"),
        (&["levels", "--now"], "needs a value"),
        (&["levels", "--now", ""], "needs a value"),
        (&["levels", "--now", "-5"], "bad --now"),
        (&["levels", "--now", "1", "--now", "2"], "more than once"),
        (&["levels", "--db", "other.db"], "more than once"),
        (&["receive", "", "1"], "bad SKU"),
        (&["receive", "A\tB", "1"], "bad SKU"),
        (&["reserve", "O\n1", "A=1"], "bad SKU or order id"),
        (&["reserve", "O1", "A"], "bad line"),
        (&["reserve", "O1", "A=0"], "bad quantity"),
        (&["reserve", "O1", "A=1", "B=1", "A=2"], "more than once"),
    ];
    for (arguments, reason) in cases {
        shop.run(arguments).assert_refused(reason);
    }
    assert!(!shop.db_path.exists());
}

#[test]
fn database_option_is_required() {
    for (arguments, reason) in [
        (vec!["levels"], "--db FILE is missing"),
        (vec!["--db", "", "levels"], "needs a value"),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_stock"))
            .args(arguments)
            .output()
            .expect("run stock");
        assert_eq!(output.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&output.stderr).contains(reason));
    }
}

#[test]
fn newer_database_is_refused() {
    let shop = TestShop::new();
    let connection = rusqlite::Connection::open(&shop.db_path).expect("open the database");
    connection
        .pragma_update(None, "user_version", 2)
        .expect("set the version");
    shop.run(&["levels"]).assert_refused("newer version");
}
