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

// x86-64 AVX kernel. Fourth lane is zero padding. Same arithmetic and site
// order for both variants. No tree reduction or reassociation of additions.
use std::arch::x86_64::*;
type Cell = [f64;4];

#[target_feature(enable="avx")]
#[inline(never)]
unsafe fn advance<const SUM: bool>(x:&[Cell], y:&mut [Cell]) -> Cell {
    let mut total = _mm256_setzero_pd();
    for start in (0..4096).step_by(4) {
        for offset in 0..4 {
        let j = start + offset;
        let [s,i,r,_] = x[j];
        let a = 0.2*s*i/(s+i+r).max(1.0);
        let b = 0.1*i;
        let delta = _mm256_setr_pd(-a,a-b,b,0.0);
        let v = _mm256_loadu_pd(x[j].as_ptr());
        let l = _mm256_loadu_pd(x[(j+4095)&4095].as_ptr());
        let h = _mm256_loadu_pd(x[(j+1)&4095].as_ptr());
        let lap = _mm256_sub_pd(_mm256_add_pd(l,h),_mm256_add_pd(v,v));
        let next = _mm256_add_pd(_mm256_add_pd(v,_mm256_mul_pd(_mm256_set1_pd(0.25),delta)),
                                 _mm256_mul_pd(_mm256_set1_pd(0.1),lap));
        _mm256_storeu_pd(y[j].as_mut_ptr(),next);
        if SUM { total = _mm256_add_pd(total,next); }
    }
    }
    let mut out=[0.0;4];
    _mm256_storeu_pd(out.as_mut_ptr(),total);
    out
}

fn simulate<const MODE:u8>(eval:&Evaluator) -> (f64,Vec<Cell>) {
    let mut x:Vec<Cell>=(0..4096).map(|j| {
        let d=(j%16) as f64;
        [999.0-d,1.0+d,0.0,0.0]
    }).collect();
    let mut y=x.clone();
    let start=Instant::now();
    for step in 1..=4096 {
        // SAFETY: main checks AVX, both buffers have 4096 complete four-lane cells.
        let mut sum=unsafe { if MODE>=3 { advance::<true>(&x,&mut y) } else { advance::<false>(&x,&mut y) } };
        if MODE==5 || MODE==2 {
            let mut reference=[0.0;4];
            for j in 0..4096 {
                if MODE==5 {
                    let [s,i,r,_]=x[j];
                    let a=0.2*s*i/(s+i+r).max(1.0);
                    let b=0.1*i;
                    let delta=[-a,a-b,b];
                    for k in 0..3 {
                        let lap=x[(j+4095)&4095][k]+x[(j+1)&4095][k]-2.0*x[j][k];
                        let expected=x[j][k]+0.25*delta[k]+0.1*lap;
                        assert_eq!(expected.to_bits(),y[j][k].to_bits());
                    }
                }
                for k in 0..3 { reference[k]+=y[j][k]; }
            }
            if MODE==5 { assert_eq!(reference.map(f64::to_bits),sum.map(f64::to_bits)); }
            sum=reference;
        }
        if MODE==3 { black_box(sum); }
        if MODE==2 || MODE>=4 {
            assert!(!black_box(eval.evaluate_conc(step as f64,&sum[..3])).violated);
        }
        std::mem::swap(&mut x,&mut y);
    }
    (start.elapsed().as_secs_f64(),x)
}

fn main() {
    assert!(is_x86_feature_detected!("avx"));
    let e=evaluator(4096000.0);
    let expected=simulate::<5>(&e).1;
    let modes:[fn(&Evaluator)->(f64,Vec<Cell>);4]=[simulate::<0>,simulate::<2>,simulate::<3>,simulate::<4>];
    for f in modes { assert_eq!(f(&e).1,expected); }
    for trial in 0..24 {
        let mut times=[0.0;4];
        for j in 0..4 {
            let k=(trial+j)%4;
            let (t,out)=modes[k](&e);
            assert_eq!(out,expected);
            times[k]=t;
        }
        println!("TIMES 4096 {:?}",times);
    }
}
