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
#[cfg(test)]
impl Tape {
    #[target_feature(enable="avx2")]
    pub(super) unsafe fn values050(&self, rate:&Rate,state:&[f64],out:&mut [f64],
        size:usize,pos:usize,k:usize,input:usize,
        slots:&mut [Block])->Option<()> {
        use std::arch::x86_64::*;
        if !self.shared || size<N {return None;}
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
