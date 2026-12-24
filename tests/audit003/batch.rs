use biosim_checks::Evaluator;
use std::io::{self, BufRead};
use serde_json::Value;

fn main() -> anyhow::Result<()> {
    for line in io::stdin().lock().lines() {
        let line = line?;
        let j: Value = serde_json::from_str(&line)?;
        let eval = Evaluator::from_json(&line)?;
        let mut row = serde_json::json!({"modelHash":j["modelHash"]});
        row[j["channel"].as_str().unwrap()] = j["state"].clone();
        let result = eval.evaluate_jsonl(serde_json::to_string(&row)?.as_bytes())?;
        let direct = if j["channel"] == "counts" {
            let v: Vec<i64> = serde_json::from_value(j["state"].clone())?;
            eval.evaluate_counts(0.0, &v)
        } else {
            let v: Vec<f64> = serde_json::from_value(j["state"].clone())?;
            eval.evaluate_conc(0.0, &v)
        };
        println!("{} {}", result.violated, direct.violated);
    }
    Ok(())
}
