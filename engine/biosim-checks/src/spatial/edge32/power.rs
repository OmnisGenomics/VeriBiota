//! ORDERED_POWER_V1. Binary64, round-to-nearest ties-to-even, gradual
//! underflow, no reassociation. Start at x. Scan the remaining exponent
//! bits from high to low, squaring then multiplying by x for a set bit.
//! The producer can use ordered_power_v1 without depending on the tape.
use std::arch::x86_64::*;

#[inline]
pub fn ordered_power_v1(x: f64, exponent: u32) -> Option<f64> {
    if !(1..=32).contains(&exponent) || !x.is_finite() { return None; }
    let mut y = x;
    for bit in (0..exponent.ilog2()).rev() {
        y *= y;
        if exponent & (1 << bit) != 0 { y *= x; }
    }
    y.is_finite().then_some(y)
}

// The caller checks AVX2. Each load/store stays within a 64-site block.
// Exponents come exclusively from validated instructions.
#[target_feature(enable="avx2")]
pub(super) unsafe fn block(a: &[f64;64], d: &mut [f64;64], power: u32) -> bool {
    debug_assert!((1..=32).contains(&power));
    let mut bad = _mm256_setzero_pd();
    let max = _mm256_set1_pd(f64::MAX);
    let sign = _mm256_set1_pd(-0.);
    for i in (0..64).step_by(4) {
        let x = _mm256_loadu_pd(a.as_ptr().add(i));
        let square = _mm256_mul_pd(x,x);
        let y = match power {
            1 => x,
            2 => square,
            3 => _mm256_mul_pd(square,x),
            4 => _mm256_mul_pd(square,square),
            _ => {
                let mut v = x;
                for bit in (0..power.ilog2()).rev() {
                    v = _mm256_mul_pd(v,v);
                    if power & (1 << bit) != 0 { v = _mm256_mul_pd(v,x); }
                }
                v
            }
        };
        bad = _mm256_or_pd(bad, _mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,y),max));
        _mm256_storeu_pd(d.as_mut_ptr().add(i),y);
    }
    _mm256_movemask_pd(bad) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn domain_and_cancellation() {
        assert_eq!(ordered_power_v1(1.,0),None);
        assert_eq!(ordered_power_v1(1.,33),None);
        assert_eq!(ordered_power_v1(f64::NAN,1),None);
        assert_eq!(ordered_power_v1(f64::INFINITY,2),None);
        assert_eq!(ordered_power_v1(f64::MAX,2),None);
        assert_eq!(ordered_power_v1(-0.,3).unwrap().to_bits(),(-0f64).to_bits());
    }

    // Exact rational vectors are generated separately before this test.
    #[test]
    #[ignore]
    fn exact_oracle() {
        use super::super::{Rate,Instruction::*,compiled::Tape};
        assert!(is_x86_feature_detected!("avx2"));
        let bytes=std::fs::read("vectors.bin").unwrap();
        let mut data=bytes.chunks_exact(8).map(|s|f64::from_le_bytes(s.try_into().unwrap()));
        let mut checked=0;
        let mut poles=0;
        let mut slots=vec![[0.;64];40];
        for p in 1..=32 {
            let tape_for = |program| {
                let rate=Rate { program, changes:vec![(0,1.)], reversible:true };
                let mut t=Tape::build(&rate).unwrap();
                t.use_ordered_powers();
                t.share(&rate);
                (rate,t)
            };
            let (rate,tape)=tape_for(vec![Read(0),Power(p)]);
            let (pole,probe)=tape_for(vec![Constant(1.),Read(0),Power(p),Read(1),Sub,Div]);
            for _ in 0..64 {
                let x:[f64;64]=std::array::from_fn(|_|data.next().unwrap());
                let expected:[f64;64]=std::array::from_fn(|_|data.next().unwrap());
                let mut output=[0.;64];
                let valid=unsafe { block(&x,&mut output,p as u32) };
                assert_eq!(valid,expected.iter().all(|a|a.is_finite()));
                for i in 0..64 {
                    let scalar=ordered_power_v1(x[i],p as u32);
                    assert_eq!(scalar.map(f64::to_bits),expected[i].is_finite().then(||expected[i].to_bits()));
                    assert_eq!(output[i].to_bits(),expected[i].to_bits());
                    checked+=1;
                }
                output.fill(0.);
                let ok=unsafe { tape.apply(&rate,&x,&mut output,64,0,0,0,1,1,&mut slots) };
                assert_eq!(ok.is_some(),valid);
                if valid { assert_eq!(output,expected); }
                // Compare 1/(x^p - b) at the pole and one ulp away.
                let mut inputs=[0.;128];
                for i in 0..64 {
                    let v=if expected[i]>=0.25 && expected[i]<=4. {x[i]}else{1.};
                    inputs[i]=v;
                    inputs[64+i]=if v==1. {1.}else{expected[i]};
                }
                assert!(unsafe {probe.apply(&pole,&inputs,&mut output,64,0,0,0,1,1,&mut slots)}.is_none());
                for v in &mut inputs[64..] {*v=f64::from_bits(v.to_bits()+1);}
                output.fill(0.);
                unsafe {probe.apply(&pole,&inputs,&mut output,64,0,0,0,1,1,&mut slots)}.unwrap();
                for i in 0..64 {
                    let b=inputs[64+i];
                    let a=f64::from_bits(b.to_bits()-1);
                    assert_eq!(output[i],1./(a-b));
                    poles+=1;
                }
            }
        }
        assert_eq!(data.next(),None);
        println!("ORACLE checked={checked} near_pole={poles}");
    }
}
