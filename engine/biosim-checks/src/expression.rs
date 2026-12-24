//! Bounded, data-only predicate language. Parse names and constants once.
mod interval;
mod filter;
use anyhow::{anyhow, ensure, Result};
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use std::collections::HashMap;
use std::cmp::Ordering;

// Positive denominator. Avoid gcd work, bound both components after each op.
#[derive(Clone, Hash, Eq, PartialEq)]
struct Q(BigInt, BigInt);

impl Q {
    fn binary(x: f64) -> Self {
        // Strip powers of two before allocating, including for subnormals.
        debug_assert!(x.is_finite());
        let bits = x.to_bits();
        let exponent = ((bits >> 52) & 2047) as i32;
        let mut m = bits & ((1u64 << 52)-1);
        if exponent != 0 { m |= 1u64 << 52; }
        if m == 0 { return Self(BigInt::zero(),BigInt::from(1)) }
        let zeros = m.trailing_zeros();
        let shift = exponent.max(1) - 1075 + zeros as i32;
        let n = BigInt::from(m >> zeros);
        let signed = if bits >> 63 == 0 { n } else { -n };
        Self(signed << shift.max(0) as usize, BigInt::from(1) << (-shift).max(0) as usize)
    }

    fn cmp(&self, b: &Self) -> Ordering {
        (&self.0 * &b.1).cmp(&(&b.0 * &self.1))
    }

    fn bounded(self) -> Result<Self> {
        ensure!(self.0.bits().max(self.1.bits()) <= 65536, "expression size limit");
        Ok(self)
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Function { Exp, Log, Sin, Cos, Sqrt }

#[derive(Clone, Hash, Eq, PartialEq)]
enum Node {
    Memo(usize,Box<Node>),
    Exact(Box<Node>),
    Call(Function, Box<Node>),
    Input(usize),
    Constant(Q),
    Abs(Box<Node>),
    Neg(Box<Node>),
    Power(Box<Node>, u32),
    Pair(Op, Box<Node>, Box<Node>),
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Op { Pow, Add, Sub, Mul, Div, Min, Max }

impl Node {
    fn eval(&self, state: &[f64]) -> Result<Q> { self.cached(state,&mut []) }

    fn cached(&self, state: &[f64], cache: &mut [Option<Q>]) -> Result<Q> {
        match self {
            Self::Memo(slot,a) => {
                if let Some(q) = &cache[*slot] { return Ok(q.clone()) }
                let q = a.cached(state,cache)?;
                cache[*slot] = Some(q.clone());
                Ok(q)
            }
            Self::Call(..) | Self::Exact(_) => unreachable!(),
            Self::Input(i) => Ok(Q::binary(state[*i])),
            Self::Constant(q) => Ok(q.clone()),
            Self::Neg(x) => { let Q(n,d) = x.cached(state,cache)?; Ok(Q(-n,d)) }
            Self::Abs(x) => { let Q(n,d) = x.cached(state,cache)?; Ok(Q(n.abs(),d)) }
            Self::Power(x, p) => {
                let Q(n,d) = x.cached(state,cache)?;
                ensure!(*p != 0 || !n.is_zero(), "undefined 0^0");
                ensure!(n.bits().max(d.bits()) * u64::from(*p) <= 65536, "power size limit");
                Q(n.pow(*p),d.pow(*p)).bounded()
            }
            Self::Pair(op,l,r) => {
                let a = l.cached(state,cache)?;
                let b = r.cached(state,cache)?;
                match op {
                    Op::Pow => unreachable!(),
                    Op::Add => Q(a.0*&b.1 + b.0*&a.1, a.1*b.1),
                    Op::Sub => Q(a.0*&b.1 - b.0*&a.1, a.1*b.1),
                    Op::Mul => Q(a.0*b.0, a.1*b.1),
                    Op::Div => {
                        ensure!(!b.0.is_zero(), "division by zero");
                        Q(a.0*b.1*b.0.signum(), a.1*b.0.abs())
                    }
                    Op::Min => if a.cmp(&b).is_le() { a } else { b },
                    Op::Max => if a.cmp(&b).is_ge() { a } else { b },
                }.bounded()
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Test { Eq, Ne, Lt, Le, Gt, Ge }
pub(super) struct Plan(Node, Test, Node, bool, usize);

impl Test {
    fn matches(&self, ord: Ordering) -> bool {
        match self {
            Test::Eq => ord.is_eq(), Test::Ne => !ord.is_eq(),
            Test::Lt => ord.is_lt(), Test::Le => ord.is_le(),
            Test::Gt => ord.is_gt(), Test::Ge => ord.is_ge(),
        }
    }
}

impl Node {
    // Within one comparison, share identical non-leaf subtrees. Keep exact
    // islands opaque when assigning interval slots. Never share across rows.
    fn visit(&self, counts: &mut HashMap<Node,usize>) {
        match self {
            Self::Pair(_,a,b) => { a.visit(counts); b.visit(counts); }
            Self::Neg(a) | Self::Abs(a) | Self::Call(_,a) | Self::Power(a,_) => a.visit(counts),
            _ => return,
        }
        *counts.entry(self.clone()).or_default() += 1;
    }

    fn share(self, slots: &HashMap<Node,usize>) -> Self {
        let slot = slots.get(&self).copied();
        let x = match self {
            Self::Pair(op,a,b) => Self::Pair(op,Box::new(a.share(slots)),Box::new(b.share(slots))),
            Self::Neg(a) => Self::Neg(Box::new(a.share(slots))),
            Self::Abs(a) => Self::Abs(Box::new(a.share(slots))),
            Self::Power(a,p) => Self::Power(Box::new(a.share(slots)),p),
            Self::Call(f,a) => Self::Call(f,Box::new(a.share(slots))),
            x => x,
        };
        if let Some(i) = slot { Self::Memo(i,Box::new(x)) } else { x }
    }

    fn rational(&self) -> bool {
        match self {
            Self::Call(..) | Self::Pair(Op::Pow, ..) => false,
            Self::Pair(_,a,b) => a.rational() && b.rational(),
            Self::Neg(a) | Self::Abs(a) | Self::Power(a,_) => a.rational(),
            _ => true,
        }
    }

    // Fold only successful rational constants. Never erase a potentially undefined operand.
    fn fold(self) -> Self {
        let result = match self {
            Self::Pair(op,a,b) => Self::Pair(op,Box::new(a.fold()),Box::new(b.fold())),
            Self::Neg(a) => Self::Neg(Box::new(a.fold())),
            Self::Abs(a) => Self::Abs(Box::new(a.fold())),
            Self::Power(a,p) => Self::Power(Box::new(a.fold()),p),
            Self::Call(Function::Sqrt,a) => match *a {
                // Evaluate the operand even when it contains a domain error.
                Self::Power(inner,2) => Self::Abs(Box::new(inner.fold())),
                other => Self::Call(Function::Sqrt,Box::new(other.fold())),
            },
            Self::Call(f,a) => Self::Call(f,Box::new(a.fold())),
            x => return x,
        };
        let constant = match &result {
            Self::Pair(op,a,b) => !matches!(op,Op::Pow) && matches!(**a,Self::Constant(_)) && matches!(**b,Self::Constant(_)),
            Self::Neg(a) | Self::Abs(a) | Self::Power(a,_) => matches!(**a,Self::Constant(_)),
            _ => false,
        };
        if constant {
            if let Ok(q) = result.eval(&[]) { return Self::Constant(q) }
        }
        result
    }

    fn group(self) -> Self {
        if self.rational() { return Self::Exact(Box::new(self)) }
        match self {
            Self::Pair(op,a,b) => Self::Pair(op,Box::new(a.group()),Box::new(b.group())),
            Self::Neg(a) => Self::Neg(Box::new(a.group())),
            Self::Abs(a) => Self::Abs(Box::new(a.group())),
            Self::Power(a,p) => Self::Power(Box::new(a.group()),p),
            Self::Call(f,a) => Self::Call(f,Box::new(a.group())),
            _ => unreachable!(),
        }
    }
}

struct Parser<'a> {
    rest: &'a str,
    names: &'a HashMap<String,usize>,
    budget: usize,
}

impl Parser<'_> {
    fn take(&mut self, s: &str) -> bool {
        self.rest = self.rest.trim_start();
        if let Some(t) = self.rest.strip_prefix(s) {
            self.rest = t;
            true
        } else { false }
    }

    fn digits(&mut self) -> &str {
        let n = self.rest.bytes().take_while(u8::is_ascii_digit).count();
        let (s,t) = self.rest.split_at(n);
        self.rest = t;
        s
    }

    fn expr(&mut self, min: u8, depth: usize) -> Result<Node> {
        ensure!(depth <= 32 && self.budget > 0, "expression too complex");
        self.budget -= 1;
        let mut x = if self.take("-") {
            Node::Neg(Box::new(self.expr(3,depth+1)?))
        } else if self.take("(") {
            let inner = self.expr(0,depth+1)?;
            ensure!(self.take(")"), "expected )");
            inner
        } else if self.rest.starts_with(|c: char| c.is_ascii_digit()) {
            let mut s = self.digits().to_owned();
            let mut places = 0;
            if self.rest.starts_with('.') {
                self.rest = &self.rest[1..];
                let tail = self.digits();
                ensure!(!tail.is_empty(), "missing decimal digits");
                places = tail.len();
                s.push_str(tail);
            }
            ensure!(s.len() <= 128, "literal too large");
            Node::Constant(Q(s.parse()?, BigInt::from(10).pow(places as u32)))
        } else {
            let n = self.rest.bytes().take_while(|c| c.is_ascii_alphanumeric() || *c == b'_').count();
            ensure!(n > 0, "expected expression");
            let (name,t) = self.rest.split_at(n);
            self.rest = t;
            if self.take("(") {
                let a = Box::new(self.expr(0,depth+1)?);
                let call = match name {
                    "abs" => Node::Abs(a),
                    "exp" => Node::Call(Function::Exp,a),
                    "log" => Node::Call(Function::Log,a),
                    "sin" => Node::Call(Function::Sin,a),
                    "cos" => Node::Call(Function::Cos,a),
                    "sqrt" => Node::Call(Function::Sqrt,a),
                    "min" | "max" | "pow" => {
                        ensure!(self.take(","), "expected comma");
                        let op = if name == "pow" { Op::Pow } else if name == "min" { Op::Min } else { Op::Max };
                        Node::Pair(op,a,Box::new(self.expr(0,depth+1)?))
                    }
                    _ => return Err(anyhow!("unsupported function {name}")),
                };
                ensure!(self.take(")"), "expected )");
                call
            } else {
                Node::Input(*self.names.get(name).ok_or_else(|| anyhow!("unknown input {name}"))?)
            }
        };
        if self.take("^") {
            self.rest = self.rest.trim_start();
            let p: u32 = self.digits().parse()?;
            ensure!(p <= 32, "exponent exceeds 32");
            x = Node::Power(Box::new(x),p);
        }
        loop {
            self.rest = self.rest.trim_start();
            let (prec,op) = match self.rest.as_bytes().first() {
                Some(b'+') => (1,Op::Add),
                Some(b'-') => (1,Op::Sub),
                Some(b'*') => (2,Op::Mul),
                Some(b'/') => (2,Op::Div),
                _ => break,
            };
            if prec < min { break }
            self.rest = &self.rest[1..];
            x = Node::Pair(op,Box::new(x),Box::new(self.expr(prec+1,depth+1)?));
        }
        Ok(x)
    }
}

impl Plan {
    #[cfg(test)]
    fn parse(source: &str, names: &HashMap<String,usize>) -> Result<Self> {
        let mut plans = vec![Self::raw(source,names)?];
        compile(&mut plans);
        Ok(plans.pop().unwrap())
    }

    pub(super) fn raw(source: &str, names: &HashMap<String,usize>) -> Result<Self> {
        ensure!(source.len() <= 4096 && source.is_ascii(), "expected up to 4096 ASCII bytes");
        let mut p = Parser { rest: source, names, budget: 128 };
        let left = p.expr(0,0)?;
        let test = if p.take("==") { Test::Eq }
            else if p.take("!=") { Test::Ne }
            else if p.take("<=") { Test::Le }
            else if p.take(">=") { Test::Ge }
            else if p.take("<") { Test::Lt }
            else if p.take(">") { Test::Gt }
            else { return Err(anyhow!("expected comparison")) };
        let right = p.expr(0,0)?;
        ensure!(p.rest.trim().is_empty(), "unexpected trailing expression");
        let (left,right) = (left.fold(),right.fold());
        let mixed = !(left.rational() && right.rational());
        let (left,right) = if mixed { (left.group(),right.group()) } else { (left,right) };
        Ok(Self(left,test,right,mixed,0))
    }

    #[cfg(test)]
    fn bounded<const P: usize>(&self, state: &[f64]) -> Result<Option<bool>> {
        self.at(state,&mut Vec::<Option<interval::I<P>>>::new())
    }

    fn at<const P: usize>(&self, state: &[f64], cache: &mut Vec<Option<interval::I<P>>>) -> Result<Option<bool>> {
        cache.resize(self.4,None);
        Ok(match (self.0.interval(state,cache)?, self.2.interval(state,cache)?) {
            (Some(a),Some(b)) => a.compare(&self.1,&b),
            _ => None,
        })
    }

    #[cfg(test)]
    fn accepts(&self,state: &[f64]) -> Result<Option<bool>> {
        self.run(state,&mut Scratch::default())
    }

    fn run(&self, state: &[f64], c: &mut Scratch) -> Result<Option<bool>> {
        if !self.3 {
            c.exact.resize(self.4,None);
            let a = self.0.cached(state,&mut c.exact)?;
            let b = self.2.cached(state,&mut c.exact)?;
            return Ok(Some(self.1.matches(a.cmp(&b))))
        }
        if let Some(x) = self.at(state,&mut c.low)? { return Ok(Some(x)) }
        if let Some(x) = self.at(state,&mut c.medium)? { return Ok(Some(x)) }
        if let Some(x) = self.at(state,&mut c.high)? { return Ok(Some(x)) }
        self.at(state,&mut c.max)
    }
}

#[derive(Default)]
pub(super) struct Scratch {
    exact: Vec<Option<Q>>,
    low: Vec<Option<interval::I<128>>>,
    medium: Vec<Option<interval::I<256>>>,
    high: Vec<Option<interval::I<512>>>,
    max: Vec<Option<interval::I<1024>>>,
}

// Only merge ordered exact bounds on identical terms. Interval comparisons
// must retain individual indeterminate outcomes even if another bound fails.
pub(super) fn compile(plans: &mut Vec<Plan>) {
    let mut limits: HashMap<(Node,Test),usize> = HashMap::new();
    let mut slots = HashMap::new();
    let mut compact: Vec<Plan> = Vec::with_capacity(plans.len());
    for p in plans.drain(..) {
        if !p.3 && matches!(p.1,Test::Lt|Test::Le|Test::Gt|Test::Ge) {
            if let Node::Constant(q) = &p.2 {
                let i = *limits.entry((p.0.clone(),p.1)).or_insert(compact.len());
                if i < compact.len() {
                    if let Node::Constant(old) = &mut compact[i].2 {
                        let tighter = match p.1 {
                            Test::Lt | Test::Le => q.cmp(old).is_lt(),
                            _ => q.cmp(old).is_gt(),
                        };
                        if tighter { *old = q.clone() }
                    }
                    continue;
                }
            }
        }
        p.0.visit(&mut slots);
        p.2.visit(&mut slots);
        compact.push(p);
    }
    slots.retain(|_,n| *n>1);
    for (i,n) in slots.values_mut().enumerate() { *n=i }
    if !slots.is_empty() {
        for p in &mut compact {
            p.0 = std::mem::replace(&mut p.0,Node::Input(0)).share(&slots);
            p.2 = std::mem::replace(&mut p.2,Node::Input(0)).share(&slots);
            p.4 = slots.len();
        }
    }
    *plans = compact;
}

pub(super) fn evaluate(plans: &[Plan], values: &[f64], out: &mut super::Outcome) -> Result<()> {
    let mut scratch = Scratch::default();
    if plans.is_empty() {return Ok(())}
    let fast=filter::enabled();
    let mut bounds=Vec::new();
    for plan in plans {
        if fast {
            if let Some(ok)=plan.filter(values,&mut bounds) {
                out.violated |= !ok;
                continue
            }
        }
        match plan.run(values,&mut scratch)? {
            Some(ok) => out.violated |= !ok,
            None => { out.violated=true; out.indeterminate=true; }
        }
    }
    Ok(())
}

// Collect contiguous input <= input comparisons for vector evaluation.
#[derive(Default)]
pub(super) struct Runs(Vec<(usize,usize,usize)>,Vec<filter::Squares>);
impl Runs {
    pub(super) fn extract(&mut self, plans: &mut Vec<Plan>) {
        self.0.clear();
        self.1.clear();
        plans.retain(|p| {
            if filter::Squares::collect(&mut self.1,p) {return false}
            if let (Node::Input(a),Test::Le,Node::Input(b)) = (&p.0,p.1,&p.2) {
                if let Some((x,y,n)) = self.0.last_mut() {
                    if *x+*n==*a && *y+*n==*b { *n+=1; return false }
                }
                self.0.push((*a,*b,1));
                return false
            }
            true
        });
    }
    pub(super) fn empty(&self) -> bool { self.0.is_empty() && self.1.is_empty() }
    pub(super) fn passes(&self, v:&[f64]) -> bool {
        if !self.1.is_empty() {
            let fast=filter::enabled();
            if !self.1.iter().all(|r| r.passes(v,fast)) {return false}
        }
        self.0.iter().all(|&(x,y,n)| le(&v[x..x+n],&v[y..y+n]))
    }
}

// Signed integer keys preserve finite binary64 ordering even with host
// denormal flushing enabled. Map both zero encodings to the same key.
fn key(x:f64) -> i64 {
    let b=x.to_bits() as i64;
    if b<0 { i64::MIN-b } else { b }
}

fn le(a:&[f64],b:&[f64]) -> bool {
    #[cfg(target_arch="x86_64")]
    if a.len()>=4 && std::is_x86_feature_detected!("avx2") {
        return unsafe { vector_le(a,b) }
    }
    a.iter().zip(b).all(|(&x,&y)| key(x)<=key(y))
}

#[cfg(target_arch="x86_64")]
#[target_feature(enable="avx2")]
unsafe fn vector_le(a:&[f64],b:&[f64]) -> bool {
    use std::arch::x86_64::*;
    let mut i=0;
    while i+4<=a.len() && i+4<=b.len() {
        let keys = |v:&[f64]| {
            let x = _mm256_loadu_si256(v.as_ptr().add(i).cast());
            let neg = _mm256_cmpgt_epi64(_mm256_setzero_si256(),x);
            _mm256_blendv_epi8(x,_mm256_sub_epi64(_mm256_set1_epi64x(i64::MIN),x),neg)
        };
        if _mm256_movemask_epi8(_mm256_cmpgt_epi64(keys(a),keys(b)))!=0 {return false}
        i+=4;
    }
    a[i..].iter().zip(&b[i..]).all(|(&x,&y)| key(x)<=key(y))
}

#[test]
fn precision_and_sharing() {
    let names = HashMap::from([("X".into(),0)]);
    let p = Plan::parse("sqrt(X)+sqrt(X) > 0",&names).unwrap();
    assert_eq!(p.4,1);
    let row = [2f64.powi(-900)];
    assert_eq!(p.bounded::<512>(&row).unwrap(),None);
    assert_eq!(p.accepts(&row).unwrap(),Some(true));
    assert_eq!(p.accepts(&[0.]).unwrap(),Some(false));
    assert_eq!(p.accepts(&[f64::from_bits(1)]).unwrap(),None);
    let q = Plan::parse("(X+1)*(X+1) == 4",&names).unwrap();
    assert_eq!(q.4,1);
    assert_eq!(q.accepts(&[1.]).unwrap(),Some(true));
}

#[test]
fn square_root_rewrite_and_binary_conversion() {
    let names = HashMap::from([("X".into(),0)]);
    let p = Plan::parse("sqrt(X^2) == abs(X)", &names).unwrap();
    assert!(!p.3);
    for x in [-3.,-0.,f64::MIN_POSITIVE,f64::from_bits(1),f64::MAX,-0.1] {
        assert_eq!(p.accepts(&[x]).unwrap(),Some(true));
        let Q(n,d) = Q::binary(x);
        assert_eq!(n << 1074usize, super::units(x)*d);
    }
    assert!(Plan::parse("sqrt((1/X)^2) > 0",&names).unwrap().accepts(&[0.]).is_err());
}
