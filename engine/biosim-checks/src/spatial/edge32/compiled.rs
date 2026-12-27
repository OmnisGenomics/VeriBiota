//! Resolve postfix stack slots once. Execute one operation over 64 sites,
//! reading fields directly and storing only intermediate results.
use super::{Instruction, Rate};
const N: usize = 64;
type Block = [f64; N];
#[derive(Clone, Copy, PartialEq)]
enum Source {
    State(usize),
    Field(usize),
    Fixed(usize),
    Slot(usize),
}
#[derive(Clone, Copy, PartialEq)]
enum Op { Add, Sub, Mul, Div, Pow(i32), Ordered(u32) }
struct Step { op: Op, a: Source, b: Source, dst: usize }
pub(super) struct Tape {
    shared: bool,
    steps: Vec<Step>,
    fixed: Vec<Block>,
    result: Source,
}

impl Tape {
    pub(super) fn use_ordered_powers(&mut self) {
        for step in &mut self.steps {
            if let Op::Pow(p) = step.op { step.op = Op::Ordered(p as u32); }
        }
    }

    pub(super) fn build(rate: &Rate) -> Option<Self> {
        use Instruction::*;
        let mut steps = Vec::new();
        let mut fixed = Vec::new();
        let mut stack = Vec::new();
        // Keep up to eight distinct powers of immutable input fields in
        // dedicated slots. Never alias these slots with evaluation scratch.
        let mut powers = Vec::new();
        for (i, code) in rate.program.iter().enumerate() {
            let src = match *code {
                Read(j) => Source::State(j),
                Field(_) => Source::Field(i),
                Constant(x) => {
                    fixed.push([x; N]);
                    Source::Fixed(fixed.len()-1)
                }
                _ => {
                    let b = *stack.last()?;
                    if !matches!(code, Power(_)) { stack.pop()?; }
                    let a = stack.pop()?;
                    let op = match *code {
                        Add => Op::Add, Sub => Op::Sub, Mul => Op::Mul,
                        Div => Op::Div, Power(k) => Op::Pow(k), _ => unreachable!(),
                    };
                    let mut dst = stack.len();
                    if let (Source::State(field), Power(k)) = (a, code) {
                        let key = (field, *k);
                        if let Some(index) = powers.iter().position(|p| *p == key) {
                            stack.push(Source::Slot(32 + index));
                            continue;
                        }
                        if powers.len() < 8 {
                            dst = 32 + powers.len();
                            powers.push(key);
                        }
                    }
                    steps.push(Step {op, a, b, dst});
                    Source::Slot(dst)
                }
            };
            stack.push(src);
            if stack.len() > 32 { return None; }
        }
        if stack.len()!=1 { return None; }
        Some(Self {shared:false, steps, fixed, result: stack[0]})
    }

    // Rebuild the program with unique, immutable slots. Only merge
    // identical ordered nodes. Never sort operands or reassociate products.
    pub(super) fn share(&mut self, rate:&Rate) {
        use Instruction::*;
        let mut steps: Vec<Step> = Vec::new();
        let mut stack = Vec::new();
        let mut fixed: Vec<Block> = Vec::new();
        for (i,code) in rate.program.iter().enumerate() {
            let src = match *code {
                Read(j) => Source::State(j),
                Field(_) => Source::Field(i),
                Constant(x) => {
                    let j = fixed.iter().position(|v|v[0].to_bits()==x.to_bits())
                        .unwrap_or_else(||{ fixed.push([x;N]); fixed.len()-1 });
                    Source::Fixed(j)
                }
                _ => {
                    // The original validated tape guarantees stack shape.
                    let b = stack.pop().unwrap();
                    let a = if matches!(code,Power(_)){b}else{stack.pop().unwrap()};
                    let op = match *code {
                        Add=>Op::Add, Sub=>Op::Sub, Mul=>Op::Mul, Div=>Op::Div,
                        Power(k)=>Op::Ordered(k as u32), _=>unreachable!()
                    };
                    if let Some(j)=steps.iter().position(|s|s.op==op && s.a==a && s.b==b) {
                        Source::Slot(j)
                    } else {
                        let dst=steps.len();
                        // Longer expressions retain the ordered stack tape.
                        if dst>=40 {return;}
                        steps.push(Step{op,a,b,dst});
                        Source::Slot(dst)
                    }
                }
            };
            stack.push(src);
        }
        self.steps=steps;
        self.fixed=fixed;
        self.result=stack[0];
        self.shared=true;
    }

    #[inline(always)]
    fn input<'a>(&'a self, src:Source, rate:&'a Rate, state:&'a [f64], stride:usize,
        offset:usize, site:usize, ready:&'a [Block]) -> &'a Block {
        match src {
            Source::Fixed(i) => &self.fixed[i],
            Source::Slot(i) => &ready[i],
            Source::State(j) => {
                let at=j*stride+offset;
                state[at..at+N].try_into().unwrap()
            }
            Source::Field(i) => {
                let Instruction::Field(ref v)=rate.program[i] else {unreachable!()};
                v[site..site+N].try_into().unwrap()
            }
        }
    }

    #[target_feature(enable="avx2")]
    unsafe fn apply_shared(&self, rate:&Rate,state:&[f64],out:&mut [f64],
        size:usize,pos:usize,dst:usize,k:usize,input:usize,output:usize,
        slots:&mut [Block])->Option<()> {
        use std::arch::x86_64::*;
        let mut end=0;
        let zero=_mm256_setzero_pd();
        let sign=_mm256_set1_pd(-0.);
        let max=_mm256_set1_pd(f64::MAX);
        let mut bad=zero;
        while end<size {
            let stop=(end+N).min(size);
            let start=stop-N;
            let skip=end-start;
            for step in &self.steps {
                let (ready,remaining)=slots.split_at_mut(step.dst);
                let a=self.input(step.a,rate,state,input*size,pos+start,k*size+start,ready);
                let b=self.input(step.b,rate,state,input*size,pos+start,k*size+start,ready);
                let d=&mut remaining[0];
                macro_rules! binary {
                    ($op:ident)=>{{
                        // Block lengths are static multiples of four.
                        for i in (0..N).step_by(4) {
                            let x=_mm256_loadu_pd(a.as_ptr().add(i));
                            let y=_mm256_loadu_pd(b.as_ptr().add(i));
                            let v=$op(x,y);
                            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,v),max));
                            _mm256_storeu_pd(d.as_mut_ptr().add(i),v);
                        }
                    }}
                }
                match step.op {
                    Op::Add=>binary!(_mm256_add_pd),
                    Op::Sub=>binary!(_mm256_sub_pd),
                    Op::Mul=>binary!(_mm256_mul_pd),
                    Op::Div=>binary!(_mm256_div_pd),
                    Op::Ordered(power)=>if !super::power::block(a,d,power){return None;},
                    Op::Pow(_)=>unreachable!()
                }
            }
            let values=self.input(self.result,rate,state,input*size,pos+start,k*size+start,slots);
            if !rate.reversible {
                for i in (0..N).step_by(4) {
                    let v=_mm256_loadu_pd(values.as_ptr().add(i));
                    bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_LT_OQ>(v,zero));
                }
            }
            for &(j,c) in &rate.changes {
                let at=j*output*size+dst+start;
                let block=&mut out[at..at+N];
                if skip==0 {
                    for i in 0..N {block[i]+=c*values[i];}
                }else{
                    for i in skip..N {block[i]+=c*values[i];}
                }
            }
            end=stop;
        }
        (_mm256_movemask_pd(bad)==0).then_some(())
    }

    // Called only after the AVX2 check in Kernel::compile. Inputs are immutable
    // throughout a plane. A final overlapping block commits its suffix once.
    #[target_feature(enable="avx2")]
    pub(super) unsafe fn apply(&self, rate: &Rate, state: &[f64], out: &mut [f64],
        size: usize, pos: usize, dst: usize, k: usize, input: usize, output: usize,
        slots: &mut [Block]) -> Option<()> {
        if self.shared {
            return self.apply_shared(rate,state,out,size,pos,dst,k,input,output,slots);
        }
        let mut end = 0;
        while end < size {
            let stop = (end + N).min(size);
            let start = stop - N;
            let skip = end - start;
            let read = |src: Source, regs: &[Block]| -> Block {
                let slice = match src {
                    Source::Fixed(i) => return self.fixed[i],
                    Source::Slot(i) => return regs[i],
                    Source::State(j) => &state[j*input*size+pos+start..],
                    Source::Field(j) => {
                        let Instruction::Field(ref values) = rate.program[j] else {unreachable!()};
                        &values[k*size+start..]
                    }
                };
                slice[..N].try_into().unwrap()
            };
            let mut bad = false;
            for step in &self.steps {
                let a = read(step.a, slots);
                let b = read(step.b, slots);
                let d = &mut slots[step.dst];
                macro_rules! eval {
                    ($i:ident, $expr:expr) => {{
                        for $i in 0..N {
                            let v = $expr;
                            bad |= !v.is_finite();
                            d[$i] = v;
                        }
                    }}
                }
                match step.op {
                    Op::Add => eval!(i, a[i]+b[i]),
                    Op::Sub => eval!(i, a[i]-b[i]),
                    Op::Mul => eval!(i, a[i]*b[i]),
                    Op::Div => eval!(i, a[i]/b[i]),
                    Op::Ordered(power) => bad |= !super::power::block(&a,d,power),
                    // A product can round differently from runtime powi on
                    // MSVC. Preserve the original evaluator for every power.
                    Op::Pow(power) => eval!(i, a[i].powi(power)),
                }
            }
            let values = read(self.result, slots);
            if !rate.reversible {
                for &v in &values { bad |= v < 0.; }
            }
            if bad { return None; }
            for &(j,c) in &rate.changes {
                let at = j*output*size+dst+start;
                let block = &mut out[at..at+N];
                if skip==0 {
                    for i in 0..N { block[i]+=c*values[i]; }
                } else {
                    for i in skip..N { block[i]+=c*values[i]; }
                }
            }
            end = stop;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_terms_and_long_fallback() {
        if !is_x86_feature_detected!("avx2") {return;}
        use Instruction::*;
        let mut program=vec![Read(0),Constant(0.5),Mul,Power(17),Constant(0.25),
            Read(0),Constant(0.5),Mul,Power(17),Add,Div];
        for long in [false,true] {
            if long { for _ in 0..45 {program.extend([Constant(0.125),Add]);} }
            let rate=Rate{program:std::mem::take(&mut program),changes:vec![(0,1.)],reversible:false};
            let mut tape=Tape::build(&rate).unwrap();
            tape.use_ordered_powers();
            tape.share(&rate);
            assert_eq!(tape.shared,!long);
            if !long {assert_eq!(tape.steps.len(),4);}
            let input:[f64;129]=std::array::from_fn(|i|0.75+i as f64/256.);
            let mut out=[0.;129];
            let mut slots=vec![[0.;64];40];
            unsafe {tape.apply(&rate,&input,&mut out,129,0,0,0,1,1,&mut slots)}.unwrap();
            for i in 0..129 {
                let x=super::super::ordered_power_v1(input[i]*0.5,17).unwrap();
                let mut value=x/(0.25+x);
                if long {for _ in 0..45 {value+=0.125;}}
                assert_eq!(out[i].to_bits(),value.to_bits());
            }
            program=rate.program;
        }
    }
    #[test]
    fn shared_rejects_hidden_overflow() {
        if !is_x86_feature_detected!("avx2") {return;}
        use Instruction::*;
        let rate=Rate{program:vec![Constant(1.),Read(0),Read(0),Mul,Div],
            changes:vec![(0,1.)],reversible:false};
        let mut tape=Tape::build(&rate).unwrap();
        tape.share(&rate);
        let mut slots=vec![[0.;64];40];
        assert!(unsafe {tape.apply(&rate,&[f64::MAX;64],&mut [0.;64],64,0,0,0,1,1,&mut slots)}.is_none());
    }
    #[test]
    fn repeated_powers_preserve_native_rounding() {
        if !is_x86_feature_detected!("avx2") { return; }
        use Instruction::*;
        for power in [2, 3, 5, 17, 32] {
            let rate = Rate {
                program: vec![Read(0), Power(power), Constant(0.25), Mul,
                              Read(0), Power(power), Add],
                changes: vec![(0,1.)], reversible: false,
            };
            let tape = Tape::build(&rate).unwrap();
            assert_eq!(tape.steps.len(), 3);
            let mut slots = vec![[0.; N]; 40];
            let mut out = [0.; N];
            for j in (0..65536).step_by(N) {
                let input: Block = std::array::from_fn(|i| 0.03125+(i+j) as f64/30001.);
                out.fill(0.);
                unsafe { tape.apply(&rate, &input, &mut out, N, 0, 0, 0, 1, 1, &mut slots) }.unwrap();
                for i in 0..N {
                    let v = input[i].powi(std::hint::black_box(power));
                    assert_eq!(out[i].to_bits(), (v * 0.25 + v).to_bits());
                }
            }
        }
    }
}

#[cfg(test)]
impl Tape {
    // Same shared tape interpreter, with the caller owning block traversal.
    #[target_feature(enable="avx2")]
    pub(super) unsafe fn block041(&self, rate:&Rate,state:&[f64],out:&mut [f64],
        size:usize,pos:usize,dst:usize,k:usize,input:usize,output:usize,
        slots:&mut [Block],start:usize,skip:usize)->Option<()> {
        use std::arch::x86_64::*;
        assert!(self.shared && skip<N && start+N<=size);
        let zero=_mm256_setzero_pd();
        let sign=_mm256_set1_pd(-0.);
        let max=_mm256_set1_pd(f64::MAX);
        let mut bad=zero;
        {
            for step in &self.steps {
                let (ready,remaining)=slots.split_at_mut(step.dst);
                let a=self.input(step.a,rate,state,input*size,pos+start,k*size+start,ready);
                let b=self.input(step.b,rate,state,input*size,pos+start,k*size+start,ready);
                let d=&mut remaining[0];
                macro_rules! binary {
                    ($op:ident)=>{{
                        // Block lengths are static multiples of four.
                        for i in (0..N).step_by(4) {
                            let x=_mm256_loadu_pd(a.as_ptr().add(i));
                            let y=_mm256_loadu_pd(b.as_ptr().add(i));
                            let v=$op(x,y);
                            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,v),max));
                            _mm256_storeu_pd(d.as_mut_ptr().add(i),v);
                        }
                    }}
                }
                match step.op {
                    Op::Add=>binary!(_mm256_add_pd),
                    Op::Sub=>binary!(_mm256_sub_pd),
                    Op::Mul=>binary!(_mm256_mul_pd),
                    Op::Div=>binary!(_mm256_div_pd),
                    Op::Ordered(power)=>if !super::power::block(a,d,power){return None;},
                    Op::Pow(_)=>unreachable!()
                }
            }
            let values=self.input(self.result,rate,state,input*size,pos+start,k*size+start,slots);
            if !rate.reversible {
                for i in (0..N).step_by(4) {
                    let v=_mm256_loadu_pd(values.as_ptr().add(i));
                    bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_LT_OQ>(v,zero));
                }
            }
            for &(j,c) in &rate.changes {
                let at=j*output*size+dst+start;
                let block=&mut out[at..at+N];
                if skip==0 {
                    for i in 0..N {block[i]+=c*values[i];}
                }else{
                    for i in skip..N {block[i]+=c*values[i];}
                }
            }
        }
        (_mm256_movemask_pd(bad)==0).then_some(())
    }

}

// Test-only value plane for the single-store RK2 experiment.
// VERIBIOTA-060. Only a diagnostic worker can opt in. The counter
// records one hit per complete invocation, independent of vector count.
#[cfg(test)]
std::thread_local! {
    static FUSED060: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}
#[cfg(test)]
pub(in super::super) fn fuse060(enable:bool) {
    FUSED060.with(|v| v.set(enable.then_some(0)));
}
#[cfg(test)]
pub(in super::super) fn hits060()->usize {
    FUSED060.with(|v| v.get().unwrap_or(0))
}

// Evaluate the five ordered tape instructions in registers. The common
// powers of two have fixed multiplication chains. Other exponents use
// the same high-bit-first scan as ordered_power_v1. No reassociation.
#[cfg(test)]
#[target_feature(enable="avx2")]
unsafe fn scaled060<const FIXED:u32>(
    src:&[f64], den:&[f64], out:&mut [f64], coeff:[f64;3], exponent:u32, reversible:bool,
)->Option<()> {
    use std::arch::x86_64::*;
    let n=out.len();
    if n<4 || src.len()!=n || den.len()!=n {return None;}
    let power=if FIXED==0 {exponent} else {FIXED};
    let a=_mm256_set1_pd(coeff[0]);
    let b=_mm256_set1_pd(coeff[1]);
    let c=_mm256_set1_pd(coeff[2]);
    let sign=_mm256_set1_pd(-0.);
    let max=_mm256_set1_pd(f64::MAX);
    let zero=_mm256_setzero_pd();
    let mut bad=zero;
    let mut end=0;
    while end<n {
        // The last group may recalculate up to three identical lanes.
        // All sources and the destination have already been bounds checked.
        let i=end.min(n-4);
        let x=_mm256_mul_pd(b,_mm256_loadu_pd(src.as_ptr().add(i)));
        let div=_mm256_add_pd(c,_mm256_loadu_pd(den.as_ptr().add(i)));
        let mut y=x;
        for bit in (0..power.ilog2()).rev() {
            y=_mm256_mul_pd(y,y);
            if power & (1<<bit)!=0 {y=_mm256_mul_pd(y,x);}
        }
        let num=_mm256_mul_pd(a,y);
        let result=_mm256_div_pd(num,div);
        // Retain every intermediate check, including hidden overflow
        // in the denominator even if the quotient happens to be zero.
        for v in [x,y,num,div,result] {
            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,v),max));
        }
        if !reversible {
            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_LT_OQ>(result,zero));
        }
        _mm256_storeu_pd(out.as_mut_ptr().add(i),result);
        end=i+4;
    }
    (_mm256_movemask_pd(bad)==0).then_some(())
}

#[cfg(test)]
impl Tape {
    #[target_feature(enable="avx2")]
    pub(super) unsafe fn values050(&self, rate:&Rate,state:&[f64],out:&mut [f64],
        size:usize,pos:usize,k:usize,input:usize,
        slots:&mut [Block])->Option<()> {
        use std::arch::x86_64::*;
        if !self.shared || size<N {return None;}
        if let Some(hits)=FUSED060.with(|v|v.get()) {
            use Instruction::*;
            if let [Constant(a),Constant(b),Read(j),Mul,Power(exp),Mul,
                    Constant(c),Read(m),Add,Div]=rate.program.as_slice() {
                if (1..=32).contains(exp) {
                    let field=|idx:usize| {
                        let at=idx.checked_mul(input)?.checked_mul(size)?.checked_add(pos)?;
                        state.get(at..at.checked_add(size)?)
                    };
                    let src=field(*j)?;
                    let den=field(*m)?;
                    let dest=out.get_mut(..size)?;
                    let args=[*a,*b,*c];
                    FUSED060.with(|v|v.set(Some(hits+1)));
                    macro_rules! run {
                        ($p:literal)=>{scaled060::<$p>(src,den,dest,args,*exp as u32,rate.reversible)}
                    }
                    return match *exp {
                        1=>run!(1), 2=>run!(2), 4=>run!(4), 8=>run!(8),
                        16=>run!(16), 32=>run!(32), _=>run!(0),
                    };
                }
            }
            // VERIBIOTA-061. Recognize whole validated postfix programs.
            // A logical coefficient plane is indexed by k, even when the
            // current state points into a wrapping three-plane buffer.
            let src = |id:&usize| {
                let at=id.checked_mul(input)?.checked_mul(size)?.checked_add(pos)?;
                state.get(at..at.checked_add(size)?)
            };
            let plane = |v:&[f64]| -> Option<usize> {
                let at=k.checked_mul(size)?;
                (at.checked_add(size)? <= v.len()).then_some(at)
            };
            let zero=_mm256_setzero_pd();
            let sign=_mm256_set1_pd(-0.);
            let max=_mm256_set1_pd(f64::MAX);
            // Each input pointer below points to a checked slice of 'size'
            // elements. Rewriting the final partial vector is safe because
            // inputs are immutable and disjoint from the output.
            macro_rules! lanes {
                ([$($name:ident),*], $i:ident, $bad:ident, $body:expr) => {{
                    $(let $name=src($name)?.as_ptr();)*
                    let out=out.get_mut(..size)?;
                    FUSED060.with(|v|v.set(Some(hits+1)));
                    let mut $bad=zero;
                    let mut end=0usize;
                    while end<size {
                        let $i=end.min(size-4);
                        let value=$body;
                        $bad=_mm256_or_pd($bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,value),max));
                        if !rate.reversible {
                            $bad=_mm256_or_pd($bad,_mm256_cmp_pd::<_CMP_LT_OQ>(value,zero));
                        }
                        _mm256_storeu_pd(out.as_mut_ptr().add($i),value);
                        end=$i+4;
                    }
                    return (_mm256_movemask_pd($bad)==0).then_some(());
                }}
            }
            // Check *every* intermediate instruction before using the final
            // quotient. In particular an infinite denominator can hide an
            // overflow by producing a finite result.
            macro_rules! checked {
                ($bad:ident,$expr:expr)=>{{
                    let v=$expr;
                    $bad=_mm256_or_pd($bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,v),max));
                    v
                }}
            }
            macro_rules! load { ($ptr:ident,$i:ident)=>{_mm256_loadu_pd($ptr.add($i))} }
            macro_rules! constant { ($c:ident)=>{_mm256_set1_pd(*$c)} }
            macro_rules! power {
                ($x:expr,$p:ident)=>{{
                    let x=$x;
                    let sq=_mm256_mul_pd(x,x);
                    match *$p {
                        1=>x,
                        2=>sq,
                        3=>_mm256_mul_pd(sq,x),
                        4=>_mm256_mul_pd(sq,sq),
                        5=>_mm256_mul_pd(_mm256_mul_pd(sq,sq),x),
                        p=>{
                            let p=p as u32;
                            let mut v=x;
                            for bit in (0..p.ilog2()).rev() {
                                v=_mm256_mul_pd(v,v);
                                if p & (1 << bit)!=0 {v=_mm256_mul_pd(v,x);}
                            }
                            v
                        }
                    }
                }}
            }
            // The tape compiler already validates ordered exponents in 1..=32.
            // Keep operand order exactly as encoded, including products that
            // use the field on the left instead of the coefficient.
            match rate.program.as_slice() {
                [Constant(a),Read(x),Mul] =>
                    lanes!([x],i,bad,_mm256_mul_pd(constant!(a),load!(x,i))),
                [Read(x),Constant(a),Mul] =>
                    lanes!([x],i,bad,_mm256_mul_pd(load!(x,i),constant!(a))),
                [Field(a),Read(x),Mul] => {
                    let coeff=a.as_ptr().add(plane(a)?);
                    lanes!([x],i,bad,_mm256_mul_pd(load!(coeff,i),load!(x,i)))
                }
                [Constant(a),Read(x),Mul,Read(y),Mul] =>
                    lanes!([x,y],i,bad,{
                        let left=checked!(bad,_mm256_mul_pd(constant!(a),load!(x,i)));
                        _mm256_mul_pd(left,load!(y,i))
                    }),
                [Constant(a),Read(x),Read(y),Sub,Mul] =>
                    lanes!([x,y],i,bad,{
                        let d=checked!(bad,_mm256_sub_pd(load!(x,i),load!(y,i)));
                        _mm256_mul_pd(constant!(a),d)
                    }),
                [Constant(a),Read(x),Read(y),Mul,Read(z),Constant(b),Mul,Sub,Mul] =>
                    lanes!([x,y,z],i,bad,{
                        let prod=checked!(bad,_mm256_mul_pd(load!(x,i),load!(y,i)));
                        let back=checked!(bad,_mm256_mul_pd(load!(z,i),constant!(b)));
                        let d=checked!(bad,_mm256_sub_pd(prod,back));
                        _mm256_mul_pd(constant!(a),d)
                    }),
                [Field(a),Read(x),Mul,Constant(b),Read(y),Add,Div] => {
                    let coeff=a.as_ptr().add(plane(a)?);
                    lanes!([x,y],i,bad,{
                        let num=checked!(bad,_mm256_mul_pd(load!(coeff,i),load!(x,i)));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),load!(y,i)));
                        _mm256_div_pd(num,den)
                    })
                }
                [Constant(a),Read(x),Power(p),Mul,Constant(b),Read(y),Add,Div]
                    if (1..=32).contains(p) =>
                    lanes!([x,y],i,bad,{
                        let raised=checked!(bad,power!(load!(x,i),p));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),raised));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),load!(y,i)));
                        _mm256_div_pd(num,den)
                    }),
                [Field(a),Read(x),Power(p),Mul,Constant(b),Read(y),Add,Div]
                    if (1..=32).contains(p) => {
                    let coeff=a.as_ptr().add(plane(a)?);
                    lanes!([x,y],i,bad,{
                        let raised=checked!(bad,power!(load!(x,i),p));
                        let num=checked!(bad,_mm256_mul_pd(load!(coeff,i),raised));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),load!(y,i)));
                        _mm256_div_pd(num,den)
                    })
                }
                [Constant(a),Read(x),Read(y),Mul,Mul,Constant(b),Read(z),Add,Div] =>
                    lanes!([x,y,z],i,bad,{
                        let prod=checked!(bad,_mm256_mul_pd(load!(x,i),load!(y,i)));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),load!(z,i)));
                        _mm256_div_pd(num,den)
                    }),
                [Constant(a),Read(x),Power(p),Mul,Constant(b),Read(y),Power(q),Add,Div]
                    if x==y && p==q && (1..=32).contains(p) =>
                    lanes!([x],i,bad,{
                        let prod=checked!(bad,power!(load!(x,i),p));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),prod));
                        _mm256_div_pd(num,den)
                    }),
                [Constant(a),Read(x),Read(y),Mul,Read(z),Mul,Mul,
                 Constant(b),Read(xx),Read(yy),Mul,Read(zz),Mul,Add,Div]
                    if x==xx && y==yy && z==zz =>
                    lanes!([x,y,z],i,bad,{
                        let xy=checked!(bad,_mm256_mul_pd(load!(x,i),load!(y,i)));
                        let prod=checked!(bad,_mm256_mul_pd(xy,load!(z,i)));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),prod));
                        _mm256_div_pd(num,den)
                    }),
                [Field(a),Constant(b),Read(x),Mul,Power(p),Mul,Constant(c),Read(y),Add,Div]
                    if (1..=32).contains(p) => {
                    let coeff=a.as_ptr().add(plane(a)?);
                    lanes!([x,y],i,bad,{
                        let scale=checked!(bad,_mm256_mul_pd(constant!(b),load!(x,i)));
                        let prod=checked!(bad,power!(scale,p));
                        let num=checked!(bad,_mm256_mul_pd(load!(coeff,i),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(c),load!(y,i)));
                        _mm256_div_pd(num,den)
                    })
                }
                [Field(a),Read(x),Constant(b),Mul,Power(p),Mul,Constant(c),Read(y),Add,Div]
                    if (1..=32).contains(p) => {
                    let coeff=a.as_ptr().add(plane(a)?);
                    lanes!([x,y],i,bad,{
                        let scale=checked!(bad,_mm256_mul_pd(load!(x,i),constant!(b)));
                        let prod=checked!(bad,power!(scale,p));
                        let num=checked!(bad,_mm256_mul_pd(load!(coeff,i),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(c),load!(y,i)));
                        _mm256_div_pd(num,den)
                    })
                }
                [Constant(a),Constant(b),Read(x),Read(y),Add,Mul,Power(p),Mul]
                    if (1..=32).contains(p) =>
                    lanes!([x,y],i,bad,{
                        let sum=checked!(bad,_mm256_add_pd(load!(x,i),load!(y,i)));
                        let scale=checked!(bad,_mm256_mul_pd(constant!(b),sum));
                        let prod=checked!(bad,power!(scale,p));
                        _mm256_mul_pd(constant!(a),prod)
                    }),
                [Constant(a),Read(x),Mul,Power(p),Constant(c),Constant(b),Read(y),Mul,Power(q),Add,Div]
                    if a.to_bits()==b.to_bits() && x==y && p==q && (1..=32).contains(p) =>
                    lanes!([x],i,bad,{
                        let scale=checked!(bad,_mm256_mul_pd(constant!(a),load!(x,i)));
                        let num=checked!(bad,power!(scale,p));
                        let den=checked!(bad,_mm256_add_pd(constant!(c),num));
                        _mm256_div_pd(num,den)
                    }),
                [Field(a),Read(x),Mul,Constant(c),Read(y),Read(z),Mul,Add,Div] => {
                    let coeff=a.as_ptr().add(plane(a)?);
                    lanes!([x,y,z],i,bad,{
                        let num=checked!(bad,_mm256_mul_pd(load!(coeff,i),load!(x,i)));
                        let prod=checked!(bad,_mm256_mul_pd(load!(y,i),load!(z,i)));
                        let den=checked!(bad,_mm256_add_pd(constant!(c),prod));
                        _mm256_div_pd(num,den)
                    })
                }
                [Constant(a),Read(x),Read(y),Sub,Mul,Constant(b),Read(z),Add,Div] =>
                    lanes!([x,y,z],i,bad,{
                        let d=checked!(bad,_mm256_sub_pd(load!(x,i),load!(y,i)));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),d));
                        let den=checked!(bad,_mm256_add_pd(constant!(b),load!(z,i)));
                        _mm256_div_pd(num,den)
                    }),
                [Constant(a),Read(x),Constant(b),Mul,Power(p),Mul,Constant(c),Read(y),Constant(d),Mul,Add,Div]
                    if x==y && b.to_bits()==d.to_bits() && (1..=32).contains(p) =>
                    lanes!([x],i,bad,{
                        let scale=checked!(bad,_mm256_mul_pd(load!(x,i),constant!(b)));
                        let prod=checked!(bad,power!(scale,p));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(c),scale));
                        _mm256_div_pd(num,den)
                    }),
                [Constant(a),Constant(b),Read(x),Read(y),Add,Mul,Power(p),Mul,Constant(c),Read(z),Add,Div]
                    if (1..=32).contains(p) =>
                    lanes!([x,y,z],i,bad,{
                        let sum=checked!(bad,_mm256_add_pd(load!(x,i),load!(y,i)));
                        let scale=checked!(bad,_mm256_mul_pd(constant!(b),sum));
                        let prod=checked!(bad,power!(scale,p));
                        let num=checked!(bad,_mm256_mul_pd(constant!(a),prod));
                        let den=checked!(bad,_mm256_add_pd(constant!(c),load!(z,i)));
                        _mm256_div_pd(num,den)
                    }),
                _=>{}
            }
        }
        let mut end=0;
        let zero=_mm256_setzero_pd();
        let sign=_mm256_set1_pd(-0.);
        let max=_mm256_set1_pd(f64::MAX);
        let mut bad=zero;
        while end<size {
            let stop=(end+N).min(size);
            let start=stop-N;
            let skip=end-start;
            for step in &self.steps {
                let (ready,remaining)=slots.split_at_mut(step.dst);
                let a=self.input(step.a,rate,state,input*size,pos+start,k*size+start,ready);
                let b=self.input(step.b,rate,state,input*size,pos+start,k*size+start,ready);
                let d=&mut remaining[0];
                macro_rules! binary {
                    ($op:ident)=>{{
                        // Block lengths are static multiples of four.
                        for i in (0..N).step_by(4) {
                            let x=_mm256_loadu_pd(a.as_ptr().add(i));
                            let y=_mm256_loadu_pd(b.as_ptr().add(i));
                            let v=$op(x,y);
                            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(_mm256_andnot_pd(sign,v),max));
                            _mm256_storeu_pd(d.as_mut_ptr().add(i),v);
                        }
                    }}
                }
                match step.op {
                    Op::Add=>binary!(_mm256_add_pd),
                    Op::Sub=>binary!(_mm256_sub_pd),
                    Op::Mul=>binary!(_mm256_mul_pd),
                    Op::Div=>binary!(_mm256_div_pd),
                    Op::Ordered(power)=>if !super::power::block(a,d,power){return None;},
                    Op::Pow(_)=>unreachable!()
                }
            }
            let values=self.input(self.result,rate,state,input*size,pos+start,k*size+start,slots);
            if !rate.reversible {
                for i in (0..N).step_by(4) {
                    let v=_mm256_loadu_pd(values.as_ptr().add(i));
                    bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_LT_OQ>(v,zero));
                }
            }
            out[end..stop].copy_from_slice(&values[skip..]);
            end=stop;
        }
        (_mm256_movemask_pd(bad)==0).then_some(())
    }

}

#[cfg(test)]
mod tests060 {
    use super::*;
    use Instruction::*;
    fn run(rate:&Rate,state:&[f64],n:usize,planes:usize,pos:usize,expected_hits:usize)->Option<Vec<f64>> {
        let mut tape=Tape::build(rate).unwrap();
        tape.use_ordered_powers();
        tape.share(rate);
        let mut slots=vec![[0.;N];40];
        let mut eval=|enabled| {
            let mut out=vec![f64::NAN;n];
            fuse060(enabled);
            let ok=unsafe {tape.values050(rate,state,&mut out,n,pos,0,planes,&mut slots)};
            assert_eq!(hits060(),if enabled {expected_hits}else{0});
            fuse060(false);
            ok.map(|_|out)
        };
        let old=eval(false);
        let new=eval(true);
        assert_eq!(old.is_some(),new.is_some());
        if let (Some(a),Some(b))=(&old,&new) {
            assert!(a.iter().zip(b).all(|(x,y)|x.to_bits()==y.to_bits()));
        }
        new
    }
    fn rate(k:i32)->Rate {
        Rate{program:vec![Constant(0.25),Constant(0.5),Read(0),Mul,Power(k),Mul,
                          Constant(0.75),Read(1),Add,Div],changes:vec![(0,-1.)],reversible:false}
    }
    #[test]
    fn fused_order_and_tails() {
        if !is_x86_feature_detected!("avx2"){return;}
        for n in [64usize,65,66,67,127,128,129,2340] {
            let state:Vec<_>=(0..n*6).map(|i|((i*349)%1024) as f64/777.).collect();
            for k in 1..=32 {
                let output=run(&rate(k),&state,n,3,n,1).unwrap();
                for (i,v) in output.iter().enumerate(){
                    let y=super::super::ordered_power_v1(0.5*state[n+i],k as u32).unwrap();
                    assert_eq!(v.to_bits(),(0.25*y/(0.75+state[4*n+i])).to_bits());
                }
            }
        }
    }
    #[test]
    fn fused_domain_and_fallback() {
        if !is_x86_feature_detected!("avx2"){return;}
        let n=67;
        for (idx,value) in [(0,f64::NAN),(n-1,f64::MAX),(n,f64::INFINITY),(2*n-1,-0.75)] {
            let mut state=vec![1.;2*n];
            state[idx]=value;
            assert!(run(&rate(8),&state,n,1,0,1).is_none());
        }
        let mut state=vec![1.;2*n];
        state[2*n-1]=f64::MAX;
        let mut hidden=rate(8);
        hidden.program[6]=Constant(f64::MAX);
        assert!(run(&hidden,&state,n,1,0,1).is_none());
        state[2*n-1]=-1.;
        let mut negative=rate(3);
        assert!(run(&negative,&state,n,1,0,1).is_none());
        negative.reversible=true;
        assert!(run(&negative,&state,n,1,0,1).is_some());
        negative.program.swap(1,2);
        assert!(run(&negative,&state,n,1,0,0).is_some());
    }
    #[test]
    fn fused_programs_and_coefficient_planes() {
        if !is_x86_feature_detected!("avx2"){return;}
        for n in [64usize,65,66,67,127,130,577] {
            // Logical plane 4 lies at slot 1 of a three-plane state ring.
            let state:Vec<_>=(0..9*n).map(|i|0.01+((i*239)%1024) as f64/1153.).collect();
            let coeff=||Field((0..5*n).map(|i|0.05+((i*173)%4096) as f64/6509.).collect());
            use Instruction::{Constant as C,Read as R,Power as P};
            let programs=vec![
                vec![C(0.7),R(1),Mul],vec![R(0),C(0.3),Mul],vec![coeff(),R(2),Mul],
                vec![C(0.8),R(1),Mul,R(0),Mul],vec![C(0.65),R(2),R(1),Sub,Mul],
                vec![C(0.42),R(2),R(0),Mul,R(1),C(0.55),Mul,Sub,Mul],
                vec![coeff(),R(1),Mul,C(0.3),R(0),Add,Div],
                vec![C(0.8),R(2),P(4),Mul,C(0.02),R(1),Add,Div],
                vec![coeff(),R(1),P(3),Mul,C(0.13),R(0),Add,Div],
                vec![C(0.7),R(2),R(0),Mul,Mul,C(0.1),R(1),Add,Div],
                vec![C(0.52),R(1),P(2),Mul,C(0.2),R(1),P(2),Add,Div],
                vec![C(0.5),R(0),R(1),Mul,R(2),Mul,Mul,C(0.1),R(0),R(1),Mul,R(2),Mul,Add,Div],
                vec![coeff(),C(0.3),R(1),Mul,P(5),Mul,C(0.22),R(2),Add,Div],
                vec![coeff(),R(2),C(0.6),Mul,P(7),Mul,C(0.2),R(0),Add,Div],
                vec![C(0.1),C(0.9),R(1),R(0),Add,Mul,P(9),Mul],
                vec![C(0.33),R(2),Mul,P(17),C(0.2),C(0.33),R(2),Mul,P(17),Add,Div],
                vec![coeff(),R(0),Mul,C(0.42),R(2),R(1),Mul,Add,Div],
                vec![C(0.6),R(2),R(1),Sub,Mul,C(0.7),R(0),Add,Div],
                vec![C(0.3),R(1),C(0.4),Mul,P(3),Mul,C(0.8),R(1),C(0.4),Mul,Add,Div],
                vec![C(0.4),C(0.6),R(1),R(0),Add,Mul,P(4),Mul,C(0.1),R(2),Add,Div],
            ];
            for program in programs {
                let rate=Rate{program,changes:vec![(0,-1.)],reversible:true};
                let mut tape=Tape::build(&rate).unwrap();
                tape.use_ordered_powers();
                tape.share(&rate);
                let mut slots=vec![[0.;64];40];
                let mut reference=vec![0.;n];
                let mut fused=vec![0.;n];
                fuse060(false);
                unsafe {tape.values050(&rate,&state,&mut reference,n,n,4,3,&mut slots)}.unwrap();
                fuse060(true);
                unsafe {tape.values050(&rate,&state,&mut fused,n,n,4,3,&mut slots)}.unwrap();
                assert_eq!(hits060(),1);
                fuse060(false);
                assert!(fused.iter().zip(&reference).all(|(x,y)|x.to_bits()==y.to_bits()));
            }
        }
    }
    #[test]
    fn fused_domain_and_hidden_invalids() {
        if !is_x86_feature_detected!("avx2"){return;}
        let n=69;
        let mut input=vec![1.;2*n];
        let mut reaction=Rate{program:vec![Constant(0.47),Read(0),Read(1),Sub,Mul],
            changes:vec![(0,-1.)],reversible:false};
        input[2*n-1]=2.;
        assert!(run(&reaction,&input,n,1,0,1).is_none());
        reaction.reversible=true;
        assert!(run(&reaction,&input,n,1,0,1).is_some());
        // A finite numerator divided by infinity could otherwise look valid.
        reaction.program=vec![Constant(0.25),Read(0),Power(4),Mul,Constant(f64::MAX),Read(1),Add,Div];
        input[2*n-1]=f64::MAX;
        assert!(run(&reaction,&input,n,1,0,1).is_none());
        let mut field=vec![0.61;n];field[n-1]=f64::NAN;
        reaction.program=vec![Field(field),Read(0),Mul];
        assert!(run(&reaction,&input,n,1,0,1).is_none());
        input[n-1]=f64::MAX;
        reaction.program=vec![Constant(0.),Read(0),Power(9),Mul,Constant(0.25),Read(1),Add,Div];
        assert!(run(&reaction,&input,n,1,0,1).is_none());
    }
    #[test]
    fn distinct_denominator_falls_back() {
        if !is_x86_feature_detected!("avx2"){return;}
        let n=67;
        let state:Vec<_>=(0..n*2).map(|i|i as f64/83.).collect();
        for program in [
            vec![Constant(0.4),Read(1),Power(3),Mul,Constant(0.5),Read(0),Power(3),Add,Div],
            vec![Constant(0.4),Read(0),Power(3),Mul,Constant(0.5),Read(0),Power(4),Add,Div],
            vec![Constant(0.5),Read(1),Constant(0.51),Mul,Power(2),Mul,Constant(0.5),Read(1),Constant(0.52),Mul,Add,Div],
            vec![Constant(0.),Read(0),Mul,Power(3),Constant(0.25),Constant(-0.),Read(0),Mul,Power(3),Add,Div],
            vec![Read(0),Read(1),Mul,Constant(0.8),Add]
        ] {
            let r=Rate{program,changes:vec![(0,-1.)],reversible:false};
            assert!(run(&r,&state,n,1,0,0).is_some());
        }
    }
}
