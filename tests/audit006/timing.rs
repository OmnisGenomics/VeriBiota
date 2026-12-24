use biosim_checks::Evaluator;
use std::{hint::black_box, time::Instant};

fn evaluator(total: f64) -> Evaluator {
    Evaluator::from_json(&serde_json::json!({
        "modelHash":"benchmark", "species":["S","I","R"],
        "checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0},
        {"type":"lin_invariant","name":"mass","proofId":"benchmark","strict":true,
         "weights":{"S":1,"I":1,"R":1},"baseline":total,
         "tolerance":{"mode":"relative","value":1e-9}}]
    }).to_string()).unwrap()
}

// Preloaded evaluator, no filesystem or parsing inside the measured region.
#[inline(never)]
fn run<const MODE: u8>(n: usize, evaluator: &Evaluator) -> (f64, [f64;3]) {
    let mut x: Vec<[f64;3]> = vec![[999.0,1.0,0.0];n];
    for (i,s) in x.iter_mut().enumerate() {
        let d = (i%16) as f64;
        s[0] -= d;
        s[1] += d;
    }
    let mut y = x.clone();
    let steps = if n==1 { 2_097_152 } else { 4096 };

    let start = Instant::now();
    for step in 1..=steps {
        let mut sum = [0.0;3];
        if n==1 {
            if step%4096==1 { x[0]=black_box([999.0,1.0,0.0]); }
            let [s,i,r] = x[0];
            let a = 0.2*s*i/(s+i+r).max(1.0);
            let b = 0.1*i;
            x[0] = [s-0.25*a,i+0.25*(a-b),r+0.25*b];
        } else {
            // One periodic ring, conservative diffusion and transfer.
            for j in 0..n {
                let [s,i,r] = x[j];
                let a = 0.2*s*i/(s+i+r).max(1.0);
                let b = 0.1*i;
                let delta = [-a,a-b,b];
                for k in 0..3 {
                    let lap = x[(j+n-1)&(n-1)][k]+x[(j+1)&(n-1)][k]-2.0*x[j][k];
                    y[j][k] = x[j][k]+0.25*delta[k]+0.1*lap;
                    if MODE>=3 { sum[k]+=y[j][k]; }
                }
            }
            std::mem::swap(&mut x,&mut y);
        }
        if MODE==1 || MODE==2 || MODE==5 {
            let mut reference=x[0];
            for v in &x[1..] {
                for k in 0..3 { reference[k]+=v[k]; }
            }
            if MODE==5 { assert_eq!(reference.map(f64::to_bits),sum.map(f64::to_bits)); }
            sum=reference;
        }
        if MODE==1 || MODE==3 { black_box(sum); }
        if MODE==2 || MODE==4 || MODE==5 {
            let o=evaluator.evaluate_conc(step as f64,&sum);
            assert!(!black_box(o).violated);
        }
        if step%4096==0 { black_box(&x); }
    }
    (start.elapsed().as_secs_f64(),black_box(x[0]))
}

// 0 simulation alone, 1 separate sum, 2 separate + checks,
// 3 fused sum, 4 fused + checks, 5 untimed comparison at every step.
fn main() {
    for n in [1,4096] {
        let e=evaluator(1000.0*n as f64);
        let expected=run::<0>(n,&e).1;
        if n>1 { run::<5>(n,&e); }
        let modes: &[fn(usize,&Evaluator)->(f64,[f64;3])] =
            &[run::<0>,run::<1>,run::<2>,run::<3>,run::<4>];
        let count=if n==1 {3} else {5};
        for f in &modes[..count] { assert_eq!(f(n,&e).1,expected); }
        for trial in 0..20 {
            let mut times=vec![0.0;count];
            for j in 0..count {
                let k=(trial+j)%count;
                let (t,out)=modes[k](n,&e);
                assert_eq!(out,expected);
                times[k]=t;
            }
            println!("TIMES {} {:?}",n,times);
        }
    }
}
