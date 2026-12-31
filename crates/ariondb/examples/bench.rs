//! cargo run --release -p ariondb --example bench -- [memories] [dimensions]
//!
//! Everything goes through the public API with encryption and the audit log on.
use ariondb::*;
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn normal(&mut self) -> f32 {
        // Sum of uniforms: close enough to a normal distribution here.
        (0..6).map(|_| (self.next() >> 40) as f32 / (1 << 24) as f32).sum::<f32>() - 3.0
    }
}

fn report(name: &str, mut us: Vec<f64>) {
    us.sort_by(f64::total_cmp);
    let p = |q: f64| us[((us.len() - 1) as f64 * q) as usize];
    println!("{name:<44} p50 {:>9.1} µs   p99 {:>9.1} µs   n={}", p(0.5), p(0.99), us.len());
}
fn time(n: usize, mut f: impl FnMut(usize)) -> Vec<f64> {
    (0..n)
        .map(|i| {
            let t = Instant::now();
            f(i);
            t.elapsed().as_secs_f64() * 1e6
        })
        .collect()
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<usize>().expect("a number"));
    let (n, dim) = (args.next().unwrap_or(20_000), args.next().unwrap_or(384));
    let dir = tempfile::tempdir()?;
    let mut r = Rng(42);
    // Embeddings of real text form clusters, so the test data does too.
    let centers: Vec<Vec<f32>> = (0..200).map(|_| (0..dim).map(|_| r.normal()).collect()).collect();
    let mut point = move || -> Vec<f32> {
        let c = &centers[r.next() as usize % centers.len()];
        c.iter().map(|x| x + 0.8 * r.normal()).collect()
    };
    let words: Vec<String> = (0..5000).map(|i| format!("w{i}")).collect();
    let mut r2 = Rng(7);
    let mut sentence = move |len: usize| {
        // Squaring makes some words common and most rare, like real language.
        let pick = |x: u64| ((x % 1000) as f64 / 1000.0).powi(2) * 4999.0;
        (0..len).map(|_| words[pick(r2.next()) as usize].as_str()).collect::<Vec<_>>().join(" ")
    };
    println!("{n} memories, {dim} dimensions, 20 words each, durability=full\n");

    let db = Db::open(dir.path(), "bench")?;
    let entities = n / 20;
    let items: Vec<NewMemory> =
        (0..n).map(|i| NewMemory::new(sentence(20)).vector(point()).about(&[&format!("entity {}", i % entities)])).collect();
    let t = Instant::now();
    for part in items.chunks(500) {
        db.remember_many("bench", part.to_vec())?;
    }
    println!("{:<44} {:>13.0} memories/s", "bulk insert (batches of 500, indexed)", n as f64 / t.elapsed().as_secs_f64());

    let mut r3 = Rng(3);
    for i in 0..entities * 2 {
        // Links are written one by one; use a scope without vectors to time that path.
        if i < 300 {
            let l = NewLink { from: format!("entity {}", i % 40), relation: "knows".into(), to: format!("entity {}", r3.next() % 40), ..Default::default() };
            db.link("bench", l)?;
        }
    }
    report("single insert, flushed to disk", time(200, |_| {
        db.remember("small", NewMemory::new("one small fact")).unwrap();
    }));

    let queries: Vec<(Vec<f32>, String)> = (0..1000).map(|_| (point(), sentence(4))).collect();
    let q = |i: usize| Query { vector: Some(queries[i].0.clone()), ..Query::new("", "bench") };
    report("recall: vector", time(1000, |i| drop(db.recall("bench", Query { hops: 0, ..q(i) }).unwrap())));
    report("recall: keyword", time(1000, |i| drop(db.recall("bench", Query { hops: 0, ..Query::new(&queries[i].1, "bench") }).unwrap())));
    report("recall: vector + keyword + graph", time(1000, |i| drop(db.recall("bench", Query { text: queries[i].1.clone(), ..q(i) }).unwrap())));
    report("neighbors: 2 hops", time(1000, |i| drop(db.neighbors("bench", &format!("entity {}", i % 40), 2, 100, View::of("bench")).unwrap())));

    // Compare with the exact answer, computed here independently of the library.
    let unit = |v: &[f32]| {
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter().map(|x| x / n).collect::<Vec<f32>>()
    };
    let all: Vec<Vec<f32>> = items.iter().map(|m| unit(m.vector.as_ref().unwrap())).collect();
    let mut found = 0;
    for (i, query) in queries.iter().enumerate().take(200) {
        let v = unit(&query.0);
        let mut best: Vec<(f32, u64)> = all.iter().enumerate().map(|(j, x)| (-x.iter().zip(&v).map(|(a, b)| a * b).sum::<f32>(), j as u64 + 1)).collect();
        best.sort_by(|a, b| a.0.total_cmp(&b.0));
        let got = db.recall("bench", Query { hops: 0, ..q(i) })?;
        found += best[..10].iter().filter(|b| got.iter().any(|g| g.memory.id == b.1)).count();
    }
    println!("{:<44} {:>12.1} %", "vector recall@10 against exact search", found as f64 / 20.0);

    drop(db);
    let bytes: u64 = std::fs::read_dir(dir.path())?.flatten().map(|f| f.metadata().unwrap().len()).sum();
    println!("{:<44} {:>10.1} MB", "size on disk", bytes as f64 / 1e6);
    let t = Instant::now();
    let db = Db::open(dir.path(), "bench")?;
    println!("{:<44} {:>10.1} ms", "open (mostly Argon2 key derivation)", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    db.recall("bench", q(0))?;
    println!("{:<44} {:>10.1} ms", "first query after open (loads the scope)", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    db.forget_scope("bench")?;
    println!("{:<44} {:>10.1} ms", "forget the whole scope", t.elapsed().as_secs_f64() * 1e3);
    Ok(())
}
