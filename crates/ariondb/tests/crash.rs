//! Kills a writing process with SIGKILL again and again, then checks that every write
//! it reported as done is still there and that nothing half-written shows up.
use ariondb::*;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

const CHILD: &str = "ARIONDB_CRASH_CHILD";

/// Not a real test: this is the process that gets killed.
#[test]
fn child() {
    let Ok(path) = std::env::var(CHILD) else { return };
    let opts = Options { memtable_mb: 1, ..Default::default() };
    let db = Db::open_with(path, "pw", opts).unwrap();
    for i in 0..u64::MAX {
        let items = (0..3).map(|n| NewMemory::new(format!("part{n} {}", "x".repeat(9000)))).collect();
        let ids = db.remember_many("s", items).unwrap();
        println!("\nACK {}", ids[2]);
        if i % 7 == 6 {
            db.forget_memory("s", ids[1]).unwrap();
            println!("\nGONE {}", ids[1]);
        }
    }
}

#[test]
fn acknowledged_writes_survive_kill() {
    let d = tempfile::tempdir().unwrap();
    let (mut last, mut gone) = (0u64, vec![]);
    for round in 0..12u64 {
        let mut c = Command::new(std::env::current_exe().unwrap())
            .args(["child", "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, d.path())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = c.stdout.take().unwrap();
        let reader = std::thread::spawn(move || BufReader::new(out).lines().map_while(|l| l.ok()).collect::<Vec<_>>());
        std::thread::sleep(std::time::Duration::from_millis(500 + round * 53));
        c.kill().unwrap();
        c.wait().unwrap();
        for line in reader.join().unwrap() {
            if let Some(id) = line.strip_prefix("ACK ") {
                last = id.parse().unwrap();
            } else if let Some(id) = line.strip_prefix("GONE ") {
                gone.push(id.parse::<u64>().unwrap());
            }
        }
        let db = Db::open(d.path(), "pw").unwrap();
        db.verify().unwrap();
        let Ok(all) = db.history("s", 1, View::of("s")) else {
            assert_eq!(last, 0);
            continue;
        };
        assert_eq!(all.len(), 1);
        let mut missing = vec![];
        for id in 1..=last + 3 {
            let there = db.get("s", id, View::of("s")).is_ok();
            assert!(!(there && gone.contains(&id)), "memory {id} came back after being forgotten");
            if id <= last && !there && !gone.contains(&id) {
                missing.push(id);
            }
        }
        // A forget that finished just before the kill may not have been reported.
        assert!(missing.len() <= 1, "round {round}: lost {missing:?}");
        gone.extend(missing);
        // Batches of three are all or nothing.
        let tail = (last + 1..=last + 3).filter(|id| db.get("s", *id, View::of("s")).is_ok()).count();
        assert!(tail == 0 || tail == 3, "half a batch survived: {tail}");
        if tail == 3 {
            last += 3;
        }
    }
    assert!(last > 100, "the child hardly wrote anything: {last}");
}
