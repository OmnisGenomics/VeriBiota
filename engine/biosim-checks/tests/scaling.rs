use biosim_checks::*;
use serde_json::json;
use std::ffi::CString;

fn bundle(formulas:&[&str]) -> String {
    json!({"modelHash":"scale","species":["X","Y"],"checks":formulas.iter()
        .map(|f|json!({"type":"expression","formula":f})).collect::<Vec<_>>()}).to_string()
}

#[test]
fn native_status_contract() {
    let raw = CString::new(bundle(&["sqrt(X) > Y"])).unwrap();
    assert_eq!(veribiota_checks_init(std::ptr::null(),raw.as_ptr(),0),0);
    let input = [4.,1., -1.,1., 4.,3., f64::from_bits(1),0., f64::NAN,1., 9.,2.];
    let mut status = [99u8;6];
    unsafe {
        assert_eq!(veribiota_checks_batch(input.as_ptr().cast(),6,2,0,status.as_mut_ptr()),0);
        assert_eq!(status,[0,1,2,3,1,0]);
        for (n,w,c) in [(0,2,0),(1,3,0),(1,2,2),(usize::MAX,2,1)] {
            assert_eq!(veribiota_checks_batch(input.as_ptr().cast(),n,w,c,status.as_mut_ptr()),-1);
        }
        let counts = [4i64,2,9,1];
        assert_eq!(veribiota_checks_batch(counts.as_ptr().cast(),2,2,1,status.as_mut_ptr()),0);
        assert_eq!(&status[..2],&[2,0]);
    }
    veribiota_checks_free();
}

#[test]
fn shared_matches_individual() {
    let checks = ["X*Y <= 7","X*Y <= 5","X*Y >= -8","X*Y >= -9","X*Y < 6",
                  "sin(X)+Y > -10","sin(X)-Y < 10","X*Y+X != 8","X*Y-Y <= 20"];
    let all = Evaluator::from_json(&bundle(&checks)).unwrap();
    let each:Vec<_> = checks.iter().map(|&f| Evaluator::from_json(&bundle(&[f])).unwrap()).collect();
    for i in -30..=30 {
        for j in -10..=10 {
            let v = [i as f64/4.,j as f64];
            let r = all.evaluate_conc(0.,&v);
            assert_eq!(r.violated,each.iter().any(|e|e.evaluate_conc(0.,&v).violated));
            assert_eq!(r.indeterminate,each.iter().any(|e|e.evaluate_conc(0.,&v).indeterminate));
        }
    }
}

#[test]
fn vector_boundaries_and_tails() {
    for n in [1,3,4,5,10,100,1000] {
        let names:Vec<_> = (0..2*n).map(|i|format!("V{i}")).collect();
        let checks:Vec<_> = (0..n).map(|i|json!({"type":"expression","formula":format!("V{i} <= V{}",n+i)})).collect();
        let e = Evaluator::from_json(&json!({"modelHash":"x","species":names,"checks":checks}).to_string()).unwrap();
        let mut data = vec![-0.;2*n];
        for i in 0..n {
            for v in [-f64::MAX,-f64::from_bits(1),0.,f64::from_bits(1),f64::MAX,f64::NAN] {
                data[i] = v;
                assert_eq!(e.evaluate_conc(0.,&data).violated,!(v<=0.));
            }
            data[i] = 0.;
        }
    }
}
