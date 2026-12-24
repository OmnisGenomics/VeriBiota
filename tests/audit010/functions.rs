use biosim_checks::Evaluator;
use std::io::{self, BufRead};
use serde_json::json;

fn main() -> anyhow::Result<()> {
    let mut stream = Vec::new();
    let mut lines = io::stdin().lock().lines();
    for name in ["exp(X)", "log(X)", "sin(X)", "cos(X)", "sqrt(X)",
                 "pow(X,0.5)", "pow(X,1.5)", "pow(X,-0.25)"] {
        let spec = json!({"modelHash":"t","species":["X","K"],
            "checks":[{"type":"expression","formula":format!("{name} < K")}]});
        let engine = Evaluator::from_json(&spec.to_string())?;
        let mut counts = [0usize;3];
        for _ in 0..125000 {
            let line = lines.next().unwrap()?;
            let (xs,ks) = line.split_once(' ').unwrap();
            let data = [xs.parse::<f64>()?,ks.parse::<f64>()?];
            let result = engine.evaluate_conc(0.,&data);
            let row = json!({"modelHash":"t","conc":data}).to_string();
            let other = engine.evaluate_jsonl(row.as_bytes())?;
            assert_eq!((result.violated,result.indeterminate),(other.violated,other.indeterminate));
            let v = if result.indeterminate { 2 } else { result.violated as usize };
            stream.push(v as u8);
            counts[v] += 1;
        }
        println!("GROUP {name} {counts:?}");
    }
    assert!(lines.next().is_none());
    std::fs::write("verdicts.bin",stream)?;
    Ok(())
}
