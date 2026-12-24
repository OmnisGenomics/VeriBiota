use biosim_checks::{
    veribiota_checks_eval, veribiota_checks_free, veribiota_checks_init, Evaluator,
    VeribiotaOutcome, VeribiotaSnapshot,
};
use serde_json::json;
use std::{ffi::CString, ptr::null};

fn bundle(formula: &str) -> String {
    json!({
        "modelHash": "example",
        "species": ["Y","X"],
        "checks": [{"type":"expression", "formula":formula}]
    }).to_string()
}

#[test]
fn exact_decimals_and_binary_inputs() {
    let e = Evaluator::from_json(&bundle("0.1 + 0.2 == 0.3")).unwrap();
    assert!(!e.evaluate_counts(0., &[0,0]).violated);
    let e = Evaluator::from_json(&bundle("X == 0.1")).unwrap();
    assert!(e.evaluate_conc(0., &[0.,0.1]).violated);
    let e = Evaluator::from_json(&bundle("X + Y > X")).unwrap();
    assert!(!e.evaluate_conc(0., &[f64::from_bits(1), f64::MAX]).violated);
}

#[test]
fn malformed_or_undefined_is_never_success() {
    for source in ["A == X","X > 0 > Y", "unknown(X) == Y", "X^33 == Y"] {
        assert!(Evaluator::from_json(&bundle(source)).is_err());
    }
    let e = Evaluator::from_json(&bundle("1/X <= Y")).unwrap();
    assert!(e.evaluate_counts(0., &[1,0]).violated);
    assert!(e.evaluate_conc(0., &[1.,f64::NAN]).violated);
    assert!(e.evaluate_jsonl(br#"{"modelHash":"example","counts":[1,0]}"#.as_slice()).is_err());
    assert!(!e.evaluate_counts(0., &[1,1]).violated);
}

#[test]
fn ffi_reloads_formula_and_checks_both_channels() {
    let counts = [9_i64,3];
    let conc = [4.0,2.0];
    let snap = VeribiotaSnapshot {
        t: 0., counts: counts.as_ptr(), counts_len: 2, conc: conc.as_ptr(), conc_len: 2,
    };
    let mut out = VeribiotaOutcome {
        t: 0., any_neg: false, violated: false, max_abs_drift: 0., max_rel_drift: 0.,
    };
    for (formula, expected) in [("Y == X^2",0),("Y == 9",2),("Y == 4",2),("Y > X",0)] {
        let json = CString::new(bundle(formula)).unwrap();
        assert_eq!(veribiota_checks_init(null(), json.as_ptr(), 0), 0);
        assert_eq!(veribiota_checks_eval(&snap, &mut out), expected);
        assert_eq!(out.violated, expected == 2);
    }
    veribiota_checks_free();
}

#[test]
fn intervals_and_domains() {
    for (source, bad, uncertain) in [
        ("sqrt(X) == 2", false,false), ("log(X) > 1",false,false),
        ("exp(Y) == exp(Y)",true,true), ("sin(X)^2+cos(X)^2 == 1",true,true),
        ("pow(X,1/2) > 3",true,false), ("exp(1000) > 0",true,true),
        ("abs(log(exp(Y))-Y) < 1/1000000",false,false),
        ("0*(1/(X-4)) == 0",true,false)
    ] {
        let e = Evaluator::from_json(&bundle(source)).unwrap();
        let r = e.evaluate_counts(0., &[1,4]);
        assert_eq!((r.violated,r.indeterminate),(bad,uncertain),"{source}");
    }
}
