mod common;

use std::io::Read;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{Finished, Shop, finish};

#[test]
fn t01_new_file_together() {
    let shop = Shop::new("t01");
    let commands: Vec<String> = (0..50)
        .map(|index| {
            if index % 2 == 0 {
                "receive A 1"
            } else {
                "levels"
            }
        })
        .map(String::from)
        .collect();

    for finished in shop.run_together(&commands) {
        finished.accepted();
    }

    assert_eq!(shop.run("levels").accepted(), "A\t25\t0\t25\n");
}

#[test]
fn t02_last_items_once() {
    let shop = Shop::new("t02");
    shop.run("receive A 10").accepted();
    let commands: Vec<String> = (0..50)
        .map(|index| format!("reserve O{index} A=1"))
        .collect();

    let (held, short): (Vec<Finished>, Vec<Finished>) = shop
        .run_together(&commands)
        .into_iter()
        .partition(|finished| finished.code == Some(0));

    assert_eq!(held.len(), 10);
    assert_eq!(short.len(), 40);
    for finished in short {
        assert_eq!(finished.refused(), "short of A: wanted 1, available 0\n");
    }
    assert_eq!(shop.run("levels").accepted(), "A\t10\t10\t0\n");
}

#[test]
fn t03_confirm_together() {
    let shop = Shop::new("t03");
    shop.run("receive A 5").accepted();
    shop.run("reserve O1 A=2").accepted();
    let commands = vec!["confirm O1".to_string(); 50];

    for finished in shop.run_together(&commands) {
        finished.accepted();
    }

    assert_eq!(shop.run("levels").accepted(), "A\t3\t0\t3\n");
    assert_eq!(shop.run("history A").accepted().lines().count(), 2);
}

#[test]
fn t04_expiry_during_wait() {
    let shop = Shop::new("t04");
    shop.run("receive A 1").accepted();
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let held_at = i64::try_from(elapsed.as_secs()).unwrap() - 897;
    shop.run_at(held_at, "reserve O1 A=1").accepted();

    // The hold is still good when confirm starts, and is over when confirm gets the lock.
    let blocker = shop.connect();
    blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
    let confirm = shop.command("confirm O1").spawn().unwrap();
    thread::sleep(Duration::from_secs(5));
    blocker.execute_batch("COMMIT").unwrap();

    assert_eq!(
        finish(confirm).refused(),
        "cannot confirm order O1: it is expired\n"
    );
    let levels = finish(shop.command("levels").spawn().unwrap()).accepted();
    assert_eq!(levels, "A\t1\t0\t1\n");
}

#[test]
fn t05_slow_reader() {
    let shop = Shop::new("t05");
    shop.run("receive A 1").accepted();
    // More text than a pipe can buffer, so `levels` blocks while it prints.
    shop.connect()
        .execute(
            "
            WITH RECURSIVE numbers (number) AS (
                SELECT 1 UNION ALL SELECT number + 1 FROM numbers WHERE number < 5000
            )
            INSERT INTO skus (sku, on_hand) SELECT printf('%0100d', number), 1 FROM numbers
            ",
            [],
        )
        .unwrap();
    let mut reader = shop.command("levels").spawn().unwrap();
    let mut first_byte = [0];
    let stdout = reader.stdout.as_mut().unwrap();
    stdout.read_exact(&mut first_byte).unwrap();

    let started = Instant::now();
    let received = finish(shop.command("receive B 1").spawn().unwrap());
    let elapsed = started.elapsed();
    let is_blocked = reader.try_wait().unwrap().is_none();
    reader.kill().unwrap();
    reader.wait().unwrap();

    received.accepted();
    assert!(elapsed < Duration::from_secs(10), "{elapsed:?}");
    assert!(
        is_blocked,
        "levels printed everything, so the test proved nothing"
    );
}
