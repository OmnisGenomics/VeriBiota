//! Bounded, data-only predicate language. Parse names and constants once.
mod interval;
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
    pub(super) fn parse(source: &str, names: &HashMap<String,usize>) -> Result<Self> {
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
        let mut slots = HashMap::new();
        left.visit(&mut slots);
        right.visit(&mut slots);
        slots.retain(|_,n| *n > 1);
        for (idx,slot) in slots.values_mut().enumerate() { *slot = idx; }
        if slots.is_empty() { return Ok(Self(left,test,right,mixed,0)) }
        Ok(Self(left.share(&slots),test,right.share(&slots),mixed,slots.len()))
    }

    fn bounded<const P: usize>(&self, state: &[f64]) -> Result<Option<bool>> {
        let mut cache = vec![None::<interval::I<P>>; self.4];
        Ok(match (self.0.interval(state,&mut cache)?, self.2.interval(state,&mut cache)?) {
            (Some(a),Some(b)) => a.compare(&self.1,&b),
            _ => None,
        })
    }

    pub(super) fn accepts(&self, state: &[f64]) -> Result<Option<bool>> {
        if !self.3 {
            let mut cache = vec![None; self.4];
            let a = self.0.cached(state,&mut cache)?;
            let b = self.2.cached(state,&mut cache)?;
            return Ok(Some(self.1.matches(a.cmp(&b))))
        }
        for run in [Self::bounded::<128>,Self::bounded::<256>,Self::bounded::<512>,Self::bounded::<1024>] {
            if let Some(ok) = run(self,state)? { return Ok(Some(ok)) }
        }
        Ok(None)
    }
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
