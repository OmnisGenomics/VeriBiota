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

use std::arch::x86_64::*;
type Cell=[f64;4];

// 0 unchecked, 1 ordered, 2 striped sum, 3 incremental change.
// Mutation is compiled out of all timed kernels.
#[target_feature(enable="avx")]
#[inline(never)]
unsafe fn advance<const M:usize,const TEST:bool>(x:&[Cell],y:&mut[Cell],prior:Cell,fault:usize,site:usize)->(Cell,bool) {
    let n=x.len();
    assert!(n==y.len() && n>=4 && n%4==0);
    let mut invalid=_mm256_setzero_pd();
    let mut sums=[_mm256_setzero_pd();4];
    for start in (0..n).step_by(4) {
        for lane in 0..4 {
            let j=start+lane;
            let [s,i,r,_]=x[j];
            let a=0.2*s*i/(s+i+r).max(1.0);
            let b=0.1*i;
            let delta=_mm256_setr_pd(-a,a-b,b,0.0);
            let v=_mm256_loadu_pd(x[j].as_ptr());
            let left=_mm256_loadu_pd(x[if j==0 {n-1} else {j-1}].as_ptr());
            let right=_mm256_loadu_pd(x[if j+1==n {0} else {j+1}].as_ptr());
            let lap=_mm256_sub_pd(_mm256_add_pd(left,right),_mm256_add_pd(v,v));
            let mut next=_mm256_add_pd(_mm256_add_pd(v,_mm256_mul_pd(_mm256_set1_pd(0.25),delta)),
                _mm256_mul_pd(_mm256_set1_pd(0.1),lap));
            if TEST && j==site && fault!=0 {
                let mut t=[0.0;4];
                _mm256_storeu_pd(t.as_mut_ptr(),next);
                match fault {
                    1=> t[0]+=1.0,
                    2=> t[1]-=1.0,
                    3=> t[2]=f64::NAN,
                    4=> {let d=n as f64*2000.0;t[0]-=d;t[1]+=d;},
                    5=> {t[1]+=t[0]+1.0;t[0]= -1.0;},
                    _=> unreachable!(),
                }
                next=_mm256_loadu_pd(t.as_ptr());
            }
            if M!=0 {
                // Unordered or negative in any site, including compensated faults.
                invalid=_mm256_or_pd(invalid,_mm256_cmp_pd::<_CMP_NGE_UQ>(next,_mm256_setzero_pd()));
            }
            _mm256_storeu_pd(y[j].as_mut_ptr(),next);
            if M==1 {sums[0]=_mm256_add_pd(sums[0],next);}
            if M==2 {sums[lane]=_mm256_add_pd(sums[lane],next);}
            if M==3 {sums[lane]=_mm256_add_pd(sums[lane],_mm256_sub_pd(next,v));}
        }
    }
    let mut result=sums[0];
    if M>=2 {
        result=_mm256_add_pd(_mm256_add_pd(sums[0],sums[1]),_mm256_add_pd(sums[2],sums[3]));
    }
    if M==3 { result=_mm256_add_pd(result,_mm256_loadu_pd(prior.as_ptr())); }
    let mut out=[0.0;4];
    _mm256_storeu_pd(out.as_mut_ptr(),result);
    (out,_mm256_movemask_pd(invalid)!=0)
}

fn sum(x:&[Cell])->Cell {
    let mut total=[0.0;4];
    for row in x {for k in 0..3 {total[k]+=row[k];}}
    total
}

fn run<const M:usize,const TEST:bool>(n:usize,steps:usize,e:&Evaluator)->(f64,Vec<Cell>) {
    let mut x:Vec<_>=(0..n).map(|j|{let d=(j%16) as f64;[999.0-d,1.0+d,0.0,0.0]}).collect();
    let mut y=x.clone();
    let mut total=sum(&x);
    let mut peak=0.0f64;
    let mut hits=[0usize;6];
    let start=Instant::now();
    for t in 0..steps {
        // Safety: main guards AVX and each load/store covers one four-lane cell.
        if TEST && t<64 {
            for f in 1..=5 {
                let site=match t {0=>0,1=>n-1,_=>t*7919%n};
                let (bad,local)=unsafe {advance::<M,true>(&x,&mut y,total,f,site)};
                let flagged=local || e.evaluate_conc(t as f64,&bad[..3]).violated;
                hits[f]+=flagged as usize;
                assert_eq!(flagged,y.iter().flatten().any(|v| !v.is_finite() || *v<0.0) || e.evaluate_conc(t as f64,&sum(&y)[..3]).violated);
            }
        }
        let (updated,invalid)=unsafe {advance::<M,false>(&x,&mut y,total,0,0)};
        total=updated;
        if M!=0 { assert!(!invalid); assert!(!black_box(e.evaluate_conc(t as f64,&total[..3])).violated); }
        if TEST {
            let reference=sum(&y);
            assert!(!e.evaluate_conc(t as f64,&reference[..3]).violated);
            if M==1 { assert_eq!(reference,total); }
            for k in 0..3 {peak=peak.max((reference[k]-total[k]).abs());}
        }
        std::mem::swap(&mut x,&mut y);
    }
    let elapsed=start.elapsed().as_secs_f64();
    if TEST {
        println!("FAULT {} {} {:?} peak={}",n,M,hits,peak);
        assert_eq!(&hits[1..],&[64;5]);
    }
    (elapsed,x)
}

fn main(){
    assert!(is_x86_feature_detected!("avx"));
    for (n,steps) in [(4096,4096),(32768,512),(98304,192),(195360,96)] {
        let e=evaluator(n as f64*1000.0);
        let expected=run::<0,false>(n,steps,&e).1;
        let modes:[fn(usize,usize,&Evaluator)->(f64,Vec<Cell>);4]=
            [run::<0,false>,run::<1,false>,run::<2,false>,run::<3,false>];
        for test in [run::<1,true>,run::<2,true>,run::<3,true>] {
            assert_eq!(test(n,steps,&e).1,expected);
        }
        for trial in 0..24 {
            let mut times=[0.0;4];
            for j in 0..4 {
                let k=(j+trial)%4;
                let (secs,out)=modes[k](n,steps,&e);
                assert_eq!(out,expected);
                times[k]=secs;
            }
            println!("TIMES {} {:?}",n,times);
        }
    }
}
