use super::*;

fn opts() -> EngineOptions {
    EngineOptions { durability: Durability::Process, memtable_bytes: 16 << 10, cache_bytes: 1 << 20 }
}
fn open(d: &Path) -> Result<Engine> {
    Engine::open(d, opts(), Box::new(|_| true))
}
fn put(e: &Engine, k: &[u8], v: &[u8]) {
    let mut b = Batch::default();
    b.put(k, v.to_vec());
    e.commit(b).unwrap();
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
type Model = BTreeMap<Vec<u8>, Vec<u8>>;
fn contents(e: &Engine, s: &Snapshot) -> Model {
    let mut m = Model::new();
    e.scan(b"", s, |k, v| {
        m.insert(k.to_vec(), v.to_vec());
        Ok(())
    })
    .unwrap();
    m
}

/// Random puts, deletes, flushes, compactions, snapshots and reopens must always
/// agree with a plain BTreeMap.
fn model_check(seeds: std::ops::RangeInclusive<u64>) {
    for seed in seeds {
        let dir = tempfile::tempdir().unwrap();
        let mut e = open(dir.path()).unwrap();
        let (mut model, mut rng) = (Model::new(), Rng(seed * 7919));
        let mut snaps: Vec<(Snapshot, Model)> = vec![];
        for step in 0..6000 {
            let r = rng.next();
            let key = format!("k{}", r % 400).into_bytes();
            match (r >> 32) % 1000 {
                0..=699 => {
                    let v = vec![step as u8; (r >> 20) as usize % 200];
                    put(&e, &key, &v);
                    model.insert(key, v);
                }
                700..=989 => {
                    let mut b = Batch::default();
                    b.delete(&key);
                    e.commit(b).unwrap();
                    model.remove(&key);
                }
                990..=992 => e.flush().unwrap(),
                993..=994 => e.compact_all().unwrap(),
                995..=997 => snaps.push((e.snapshot(), model.clone())),
                _ => {
                    for (s, m) in snaps.drain(..) {
                        assert_eq!(contents(&e, &s), m, "snapshot, seed {seed}");
                    }
                    drop(e);
                    e = open(dir.path()).unwrap();
                }
            }
            let probe = format!("k{}", rng.next() % 400).into_bytes();
            assert_eq!(e.get(&probe).unwrap().as_deref(), model.get(&probe).map(|v| &v[..]), "seed {seed} step {step}");
        }
        for (s, m) in &snaps {
            assert_eq!(&contents(&e, s), m);
        }
        assert_eq!(contents(&e, &e.snapshot()), model);
        e.verify().unwrap();
    }
}

#[test]
fn behaves_like_a_btreemap_1() {
    model_check(1..=2);
}
#[test]
fn behaves_like_a_btreemap_2() {
    model_check(3..=4);
}
#[test]
fn behaves_like_a_btreemap_3() {
    model_check(5..=6);
}
#[test]
fn behaves_like_a_btreemap_4() {
    model_check(7..=8);
}

fn only(dir: &Path, ext: &str) -> PathBuf {
    let mut v: Vec<_> =
        std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == ext)).collect();
    v.sort();
    v.pop().unwrap()
}
fn copy(from: &Path, to: &Path) {
    for f in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(f.path(), to.join(f.file_name())).unwrap();
    }
}

/// Cut the log at every possible byte: we must recover exactly the whole batches
/// before the cut, never half a batch.
#[test]
fn torn_log_recovers_a_clean_prefix() {
    let src = tempfile::tempdir().unwrap();
    let e = open(src.path()).unwrap();
    let mut ends = vec![];
    for i in 0..8u8 {
        let mut b = Batch::default();
        b.put(&[b'a', i], vec![i; 9]);
        b.put(&[b'b', i], vec![i; 5]);
        e.commit(b).unwrap();
        ends.push(std::fs::metadata(only(src.path(), "wal")).unwrap().len());
    }
    let full = *ends.last().unwrap();
    let (src, ends) = (src.path(), &ends);
    std::thread::scope(|s| {
        for t in 0..8 {
            s.spawn(move || {
                for cut in (t..=full).step_by(8) {
                    let d = tempfile::tempdir().unwrap();
                    copy(src, d.path());
                    File::options().write(true).open(only(d.path(), "wal")).unwrap().set_len(cut).unwrap();
                    let r = open(d.path()).unwrap();
                    let whole = ends.iter().filter(|e| **e <= cut).count();
                    for i in 0..8u8 {
                        let want = (i as usize) < whole;
                        assert_eq!(r.get(&[b'a', i]).unwrap().is_some(), want, "cut {cut} batch {i}");
                        assert_eq!(r.get(&[b'b', i]).unwrap().is_some(), want, "cut {cut} batch {i}");
                    }
                }
            });
        }
    });
}

#[test]
fn damage_is_reported_not_hidden() {
    // Middle of the log: acknowledged data follows, so opening must fail.
    let d = tempfile::tempdir().unwrap();
    let e = open(d.path()).unwrap();
    for i in 0..5u8 {
        put(&e, &[i], &[i; 50]);
    }
    drop(e);
    let w = only(d.path(), "wal");
    let mut raw = std::fs::read(&w).unwrap();
    raw[40] ^= 1;
    std::fs::write(&w, raw).unwrap();
    assert!(matches!(open(d.path()), Err(Error::Corruption(_))));

    // Every single-bit flip in a table file must be caught.
    let d = tempfile::tempdir().unwrap();
    let e = open(d.path()).unwrap();
    for i in 0..20u8 {
        put(&e, &[i], &[i; 30]);
    }
    e.flush().unwrap();
    drop(e);
    let t = only(d.path(), "sst");
    let good = std::fs::read(&t).unwrap();
    for i in 0..good.len() {
        let mut bad = good.clone();
        bad[i] ^= 1 << (i % 8);
        std::fs::write(&t, bad).unwrap();
        let caught = open(d.path()).and_then(|e| e.verify()).is_err();
        assert!(caught, "flip at byte {i} of {} went unnoticed", good.len());
    }
}

#[test]
fn missing_manifest_is_not_an_empty_database() {
    let d = tempfile::tempdir().unwrap();
    put(&open(d.path()).unwrap(), b"k", b"v");
    std::fs::remove_file(d.path().join("MANIFEST")).unwrap();
    assert!(matches!(open(d.path()), Err(Error::Corruption(_))));
}

#[test]
fn concurrent_writers_and_readers() {
    let d = tempfile::tempdir().unwrap();
    let mut o = opts();
    o.durability = Durability::Full;
    let e = Engine::open(d.path(), o, Box::new(|_| true)).unwrap();
    std::thread::scope(|s| {
        for t in 0..8u8 {
            let e = &e;
            s.spawn(move || {
                for i in 0..60u8 {
                    // Both keys are written together, so a snapshot sees both or neither.
                    let mut b = Batch::default();
                    b.put(&[t, 0], vec![i; 400]);
                    b.put(&[t, 1], vec![i; 400]);
                    e.commit(b).unwrap();
                    assert_eq!(e.get(&[t, 0]).unwrap().unwrap()[0], i);
                }
            });
        }
        let e = &e;
        s.spawn(move || {
            for _ in 0..200 {
                let m = contents(e, &e.snapshot());
                for t in 0..8u8 {
                    assert_eq!(m.get(&vec![t, 0]), m.get(&vec![t, 1]), "torn batch");
                }
            }
        });
    });
}
