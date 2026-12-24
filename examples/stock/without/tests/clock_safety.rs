mod common;

use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::{TestShop, wait_outcome};
use rusqlite::Connection;

#[test]
fn earlier_clock_cannot_oversell() {
    let shop = TestShop::new();
    shop.read_at(1000, &["receive", "X", "1"]);
    shop.read_at(1000, &["reserve", "A", "X=1"]);
    shop.read_at(1900, &["reserve", "B", "X=1"]);

    shop.run_at(1899, &["confirm", "A"])
        .assert_refused("it is expired");
    shop.read_at(1901, &["confirm", "B"]);
    assert_eq!(shop.read_at(1901, &["levels"]), "X\t0\t0\t0\n");
}

/// Fails if `stock` reads the clock before it gets the write lock.
#[test]
fn hold_expires_during_lock_wait() {
    let shop = TestShop::new();
    let real_time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs();
    let held_at = i64::try_from(real_time).expect("the time fits") - 897;
    shop.read_at(held_at, &["receive", "X", "1"]);
    shop.read_at(held_at, &["reserve", "A", "X=1"]);

    let connection = Connection::open(&shop.db_path).expect("open the database");
    connection
        .execute_batch("BEGIN IMMEDIATE")
        .expect("take the write lock");
    let confirm = shop.spawn(&["confirm", "A"]);
    thread::sleep(Duration::from_secs(5));
    connection
        .execute_batch("ROLLBACK")
        .expect("release the write lock");

    wait_outcome(confirm).assert_refused("it is expired");
}
