use biosim_checks::Evaluator;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let json = r#"{"modelHash":"test","species":["A","B","C"],
      "checks":[{"type":"expression","formula":"A^2/(B^2+A^2) <= C"}]}"#;
    let mut times = Vec::new();
    for _ in 0..10000 {
        let start = Instant::now();
        black_box(Evaluator::from_json(black_box(json)).unwrap());
        times.push(start.elapsed().as_nanos());
    }
    times.sort_unstable();
    println!("PLAN ns median {} p95 {} p99 {}", times[5000], times[9500], times[9900]);
    let eval = Evaluator::from_json(json).unwrap();
    let start = Instant::now();
    let mut failures = 0;
    for i in 0..100000 {
        failures += eval.evaluate_conc(0., &[i as f64,50000.,0.5]).violated as usize;
    }
    assert_eq!(failures,49999);
    println!("REUSE ns/sample {}", start.elapsed().as_nanos()/100000);
}
