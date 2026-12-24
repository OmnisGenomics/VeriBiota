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
fn run(n: usize, every: usize, evaluator: &Evaluator) -> (f64, [f64;3]) {
    let mut x: Vec<[f64;3]> = vec![[999.0,1.0,0.0];n];
    for (i,s) in x.iter_mut().enumerate() {
        let d = (i%16) as f64;
        s[0] -= d;
        s[1] += d;
    }
    let mut y = x.clone();
    let steps = if n==1 { 2_097_152 } else { 4096 };
    let mut next = every;
    let start = Instant::now();
    for step in 1..=steps {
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
                }
            }
            std::mem::swap(&mut x,&mut y);
        }
        if step==next {
            let mut sum=x[0];
            for v in &x[1..] {
                for k in 0..3 { sum[k]+=v[k]; }
            }
            let o=evaluator.evaluate_conc(step as f64,&sum);
            assert!(!black_box(o).violated);
            next+=every;
        }
        if step%4096==0 { black_box(&x); }
    }
    (start.elapsed().as_secs_f64(),black_box(x[0]))
}

fn main() {
    for n in [1,4096] {
        let e=evaluator(1000.0*n as f64);
        let intervals: &[usize]=if n==1 { &[1,64,512,2048,4096] } else { &[1,4,16,64] };
        let expected=run(n,0,&e).1;
        run(n,intervals[1],&e);
        for &every in intervals {
            let mut samples=Vec::new();
            for trial in 0..12 {
                let mut pair=[0.0;2];
                for j in 0..2 {
                    let idx=(trial+j)%2;
                    let (t,out)=run(n,idx*every,&e);
                    assert_eq!(out,expected);
                    pair[idx]=t;
                }
                samples.push([pair[0],pair[1],100.0*(pair[1]/pair[0]-1.0)]);
            }
            println!("BENCH {} {} {:?}",n,every,samples);
        }
    }
}
