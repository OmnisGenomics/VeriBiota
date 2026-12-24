//! Closed intervals with endpoints in units of 2^-P. All rounding is outward.
use super::{Node, Op, Q, Test, Function};
use anyhow::{ensure, Result};
use num_bigint::BigInt as Z;
use num_traits::{Signed, Zero};
use std::sync::OnceLock;

fn unit<const P: usize>() -> Z { Z::from(1) << P }
fn floor(a: Z, b: &Z) -> Z {
    debug_assert!(b.is_positive());
    if a.is_negative() { (a + 1) / b - 1 } else { a / b }
}

#[derive(Clone)]
pub(super) struct I<const P: usize>(Z,Z);

impl<const P: usize> I<P> {
    fn point(x: Z) -> Self { Self(x.clone(),x) }
    fn one() -> Self { Self::point(unit::<P>()) }
    fn ratio(Q(n,d): Q) -> Self { Self::point(n << P).scale(&d) }
    fn scale(&self,d: &Z) -> Self { Self(floor(self.0.clone(),d),-floor(-&self.1,d)) }
    fn add(&self,b: &Self) -> Self { Self(&self.0+&b.0,&self.1+&b.1) }
    fn neg(&self) -> Self { Self(-&self.1,-&self.0) }
    fn sub(&self,b: &Self) -> Self { self.add(&b.neg()) }
    fn mul(&self,b: &Self) -> Self {
        let p = [&self.0*&b.0,&self.0*&b.1,&self.1*&b.0,&self.1*&b.1];
        Self(p.iter().min().unwrap() >> P,-((-p.iter().max().unwrap()) >> P))
    }
    fn has_zero(&self) -> bool { !self.0.is_positive() && !self.1.is_negative() }
    fn div(&self,b: &Self) -> Option<Self> {
        if b.has_zero() { return None }
        if b.1.is_negative() { return self.neg().div(&b.neg()) }
        let n = unit::<P>() << P;
        Some(self.mul(&Self(floor(n.clone(),&b.1),-floor(-n,&b.0))))
    }
    fn widen(&self) -> Self { Self(&self.0-1,&self.1+1) }
    fn bits(&self) -> u64 { self.0.bits().max(self.1.bits()) }
    fn sqrt(&self) -> Option<Self> {
        if self.0.is_negative() { return None }
        let hi = &self.1 << P;
        let root = hi.sqrt();
        let extra = u32::from(&root*&root != hi);
        Some(Self((&self.0 << P).sqrt(),root+extra))
    }

    // log(m) = 2 sum z^(2k+1)/(2k+1), z=(m-1)/(m+1).
    // 1 <= m <= 2. Tail <= 2*(1/3)^(2N+1)/(1-1/9) < 2^-P for N = floor(P/3)+6.
    fn log_m(&self) -> Self {
        let z = self.sub(&Self::one()).div(&self.add(&Self::one())).unwrap();
        let square = z.mul(&z);
        let mut term = z.clone();
        let mut sum = z;
        for k in 1..(P/3+6) {
            term = term.mul(&square);
            sum = sum.add(&term.scale(&Z::from(2*k+1)));
        }
        sum.add(&sum).widen()
    }
    fn log_point(x: &Z) -> Self {
        if *x == unit::<P>() { return Self::point(Z::zero()) }
        static LN2: [OnceLock<(Z,Z)>; 4] = [const { OnceLock::new() }; 4];
        let (lo,hi) = LN2[(P/128).ilog2() as usize].get_or_init(|| {
            let v = Self::point(unit::<P>()*2).log_m();
            (v.0,v.1)
        });
        let ln2 = Self(lo.clone(),hi.clone());
        let k = x.bits() as i32 - 1 - P as i32;
        let m = Self::ratio(Q(x.clone(), Z::from(1) << (x.bits()-1) as usize));
        m.log_m().add(&ln2.mul(&Self::point(Z::from(k) << P)))
    }
    fn log(&self) -> Option<Self> {
        if !self.0.is_positive() { return None }
        let a = Self::log_point(&self.0);
        if self.0 == self.1 { Some(a) } else { Some(Self(a.0,Self::log_point(&self.1).1)) }
    }
    fn series(&self,f: Function) -> Option<Self> {
        use Function::*;
        if self.0.is_zero() && self.1.is_zero() {
            return Some(if matches!(f,Sin) { self.clone() } else { Self::one() })
        }
        let steps = self.bits().saturating_sub(P as u64 - 1) as usize;
        if steps > 10 { return None }
        let x = self.scale(&(Z::from(1) << steps));
        // |x| <= 1/2. At degree 32 the remainder is below 2^-128.
        // Each extra term reduces the bound by at least 2^6.
                let mut term = Self::one();
        let mut a = Self::one();
        let mut s = Self::point(Z::zero());
        for i in 1..=(32+(P-128+5)/6) {
            term = term.mul(&x).scale(&Z::from(i));
            if matches!(f,Exp) { a = a.add(&term); continue }
            match i%4 {
                0 => a = a.add(&term),
                1 => s = s.add(&term),
                2 => a = a.sub(&term),
                _ => s = s.sub(&term),
            }
        }
        a = a.widen();
        s = s.widen();
        for _ in 0..steps {
            if matches!(f,Exp) { a = a.mul(&a); }
            else {
                let t = s.mul(&a);
                a = a.mul(&a).sub(&s.mul(&s));
                s = t.add(&t);
            }
        }
        Some(if matches!(f,Sin) { s } else { a })
    }
    pub(super) fn compare(&self, test: &Test, b: &Self) -> Option<bool> {
        use Test::*;
        let ord = if self.1 < b.0 { Some(std::cmp::Ordering::Less) }
            else if self.0 > b.1 { Some(std::cmp::Ordering::Greater) }
            else if self.0 == self.1 && b.0 == b.1 { Some(std::cmp::Ordering::Equal) }
            else { None };
        match test {
            Le if self.1 <= b.0 => Some(true),
            Ge if self.0 >= b.1 => Some(true),
            Lt if self.0 >= b.1 => Some(false),
            Gt if self.1 <= b.0 => Some(false),
            _ => ord.map(|o| test.matches(o)),
        }
    }
}

impl Node {
    pub(super) fn interval<const P: usize>(&self, state: &[f64], cache: &mut [Option<I<P>>]) -> Result<Option<I<P>>> {
        macro_rules! val { ($e:expr) => { match $e { Some(v) => v, None => return Ok(None) } } }
        let v = match self {
            Self::Memo(slot,a) => {
                if let Some(x) = &cache[*slot] { return Ok(Some(x.clone())) }
                let x = val!(a.interval(state,cache)?);
                cache[*slot] = Some(x.clone());
                x
            }
            Self::Exact(a) => I::ratio(a.eval(state)?),
            Self::Neg(a) => val!(a.interval(state,cache)?).neg(),
            Self::Abs(a) => {
                let x = val!(a.interval(state,cache)?);
                if x.has_zero() { I(Z::zero(),(-x.0).max(x.1)) }
                else if x.0.is_negative() { x.neg() } else { x }
            }
            Self::Call(f,a) => {
                let x = val!(a.interval(state,cache)?);
                match f {
                    Function::Sqrt => { ensure!(!x.1.is_negative(),"sqrt domain"); val!(x.sqrt()) }
                    Function::Log => { ensure!(x.1.is_positive(),"log domain"); val!(x.log()) }
                    _ => val!(x.series(*f)),
                }
            }
            Self::Power(a,p) => {
                let x = val!(a.interval(state,cache)?);
                if *p == 0 && x.has_zero() { return Ok(None) }
                let mut y = I::one();
                for _ in 0..*p {
                    y = y.mul(&x);
                    if y.bits()>65536 { return Ok(None) }
                }
                y
            }
            Self::Pair(op,a,b) => {
                let x = val!(a.interval(state,cache)?);
                let y = val!(b.interval(state,cache)?);
                match op {
                    Op::Add => x.add(&y), Op::Sub => x.sub(&y), Op::Mul => x.mul(&y),
                    Op::Min => I(x.0.min(y.0),x.1.min(y.1)),
                    Op::Max => I(x.0.max(y.0),x.1.max(y.1)),
                    Op::Div => {
                        ensure!(!(y.0.is_zero() && y.1.is_zero()),"division by zero");
                        val!(x.div(&y))
                    }
                    Op::Pow => {
                        ensure!(x.1.is_positive(),"pow requires positive base");
                        val!(val!(x.log()).mul(&y).series(Function::Exp))
                    }
                }
            }
            _ => unreachable!("rational leaves are grouped at plan time"),
        };
        Ok((v.bits() <= 65536).then_some(v))
    }
}
