//! Resolve postfix stack slots once. Execute one operation over 64 sites,
//! reading fields directly and storing only intermediate results.
use super::{Instruction, Rate};
const N: usize = 64;
type Block = [f64; N];
#[derive(Clone, Copy)]
enum Source {
    State(usize),
    Field(usize),
    Fixed(usize),
    Slot(usize),
}
enum Op { Add, Sub, Mul, Div, Pow(i32), Ordered(u32) }
struct Step { op: Op, a: Source, b: Source, dst: usize }
pub(super) struct Tape {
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
        Some(Self {steps, fixed, result: stack[0]})
    }

    // Called only after the AVX2 check in Kernel::compile. Inputs are immutable
    // throughout a plane. A final overlapping block commits its suffix once.
    #[target_feature(enable="avx2")]
    pub(super) unsafe fn apply(&self, rate: &Rate, state: &[f64], out: &mut [f64],
        size: usize, pos: usize, dst: usize, k: usize, input: usize, output: usize,
        slots: &mut [Block]) -> Option<()> {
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
