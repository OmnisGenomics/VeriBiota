use biosim_checks::Evaluator;
use serde_json::{json, Value};
use std::io::{self, BufRead};

// Translate only the historical corpus, independently of production dispatch.
fn translate(j: &mut Value) {
    let mut plans = vec![];
    for c in j["checks"].as_array().unwrap() {
        let mut add = |formula: String| plans.push(json!({"type":"expression","formula":formula}));
        if c["type"] == "lin_invariant" {
            assert_eq!(c["strict"], true);
            let sum = c["weights"].as_object().unwrap().iter()
                .map(|(k,v)| format!("{v}*{k}")).collect::<Vec<_>>().join("+");
            let base = &c["baseline"];
            let tol = &c["tolerance"]["value"];
            let limit = if c["tolerance"]["mode"] == "relative" {
                format!("abs({base})*{tol}")
            } else { tol.to_string() };
            add(format!("abs(({sum})-({base})) <= {limit}"));
        } else {
            assert!(matches!(c["type"].as_str(),Some("positivity_counts"|"positivity_conc")));
            for name in c["species"].as_array().unwrap() {
                add(format!("{} >= -{}",name.as_str().unwrap(),c.get("tolerance").unwrap_or(&json!(0))));
            }
        }
    }
    j["checks"] = Value::Array(plans);
}

fn main() -> anyhow::Result<()> {
    let mut direct = Vec::new();
    let mut lines = Vec::new();
    for line in io::stdin().lock().lines() {
        let mut j: Value = serde_json::from_str(&line?)?;
        translate(&mut j);
        let eval = Evaluator::from_json(&j.to_string())?;
        let mut row = json!({"modelHash":j["modelHash"]});
        row[j["channel"].as_str().unwrap()] = j["state"].clone();
        lines.push(eval.evaluate_jsonl(row.to_string().as_bytes())?.violated as u8);
        let bad = if j["channel"] == "counts" {
            eval.evaluate_counts(0., &serde_json::from_value::<Vec<i64>>(j["state"].take())?).violated
        } else {
            eval.evaluate_conc(0., &serde_json::from_value::<Vec<f64>>(j["state"].take())?).violated
        };
        direct.push(bad as u8);
    }
    std::fs::write("formula0.bin", lines)?;
    std::fs::write("formula1.bin", direct)?;
    Ok(())
}
