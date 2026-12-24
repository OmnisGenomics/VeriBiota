
#[cfg(test)]
mod precision_regression {
    use super::*;

    #[test]
    fn compare_both_paths() {
        let mut seed = 41u64;
        let mut native = 0;
        let mut wide = 0;
        for relative in [false, true] {
            for weight in [1i64, -7, i64::MAX] {
                let bundle = serde_json::json!({"modelHash":"probe","species":["A","B"],
                    "checks":[{"type":"lin_invariant","name":"a","proofId":"probe",
                    "weights":{"A":weight,"B":-weight},"baseline":-1.5,"strict":true,
                    "tolerance":{"mode":if relative {"relative"} else {"absolute"},"value":0.1}}]});
                let eval = Evaluator::from_json(&bundle.to_string()).unwrap();
                let inv = &eval.inner.invariants[0];
                for i in 0..10000 {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let x = match i%4 {
                        0 => f64::from_bits(1),
                        1 => (seed >> 11) as f64,
                        2 => (seed as i64 % 10000) as f64 / 4096.0,
                        _ => if i%8==3 { -1.35 } else { -1.65 },
                    };
                    let values = [x, if i%5==0 { x } else { 0.0 }];
                    let expected = inv.wide_drift(&values);
                    if inv.native_drift(&values).is_some() { native+=1; } else { wide+=1; }
                    let result = eval.evaluate_conc(0.0, &values);
                    assert_eq!((result.violated,result.max_abs_drift),expected);
                }
            }
        }
        assert!(native>0 && wide>0);
        println!("PATHS native={} wide={}",native,wide);
    }
}
