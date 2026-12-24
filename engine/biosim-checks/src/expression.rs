//! Bounded, data-only predicate language. Parse names and constants once.
use anyhow::{anyhow, ensure, Result};
use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use std::collections::HashMap;
use std::cmp::Ordering;

// Positive denominator. Avoid gcd work, bound both components after each op.
#[derive(Clone)]
struct Q(BigInt, BigInt);

impl Q {
    fn binary(x: f64) -> Self {
        let n = super::units(x);
        let shift = n.trailing_zeros().unwrap_or(1074).min(1074) as usize;
        Self(n >> shift, BigInt::from(1) << (1074 - shift))
    }

    fn cmp(&self, b: &Self) -> Ordering {
        (&self.0 * &b.1).cmp(&(&b.0 * &self.1))
    }

    fn bounded(self) -> Result<Self> {
        ensure!(self.0.bits().max(self.1.bits()) <= 65536, "expression size limit");
        Ok(self)
    }
}

enum Node {
    Input(usize),
    Constant(Q),
    Abs(Box<Node>),
    Neg(Box<Node>),
    Power(Box<Node>, u32),
    Pair(Op, Box<Node>, Box<Node>),
}

#[derive(Clone, Copy)]
enum Op { Add, Sub, Mul, Div, Min, Max }

impl Node {
    fn eval(&self, state: &[f64]) -> Result<Q> {
        match self {
            Self::Input(i) => Ok(Q::binary(state[*i])),
            Self::Constant(q) => Ok(q.clone()),
            Self::Neg(x) => { let Q(n,d) = x.eval(state)?; Ok(Q(-n,d)) }
            Self::Abs(x) => { let Q(n,d) = x.eval(state)?; Ok(Q(n.abs(),d)) }
            Self::Power(x, p) => {
                let Q(n,d) = x.eval(state)?;
                ensure!(*p != 0 || !n.is_zero(), "undefined 0^0");
                ensure!(n.bits().max(d.bits()) * u64::from(*p) <= 65536, "power size limit");
                Q(n.pow(*p),d.pow(*p)).bounded()
            }
            Self::Pair(op,l,r) => {
                let a = l.eval(state)?;
                let b = r.eval(state)?;
                match op {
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
pub(super) struct Plan(Node, Test, Node);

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
                    "min" | "max" => {
                        ensure!(self.take(","), "expected comma");
                        let op = if name == "min" { Op::Min } else { Op::Max };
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
        Ok(Self(left,test,right))
    }

    pub(super) fn accepts(&self, state: &[f64]) -> Result<bool> {
        let ord = self.0.eval(state)?.cmp(&self.2.eval(state)?);
        Ok(match self.1 {
            Test::Eq => ord.is_eq(), Test::Ne => !ord.is_eq(),
            Test::Lt => ord.is_lt(), Test::Le => ord.is_le(),
            Test::Gt => ord.is_gt(), Test::Ge => ord.is_ge(),
        })
    }
}
