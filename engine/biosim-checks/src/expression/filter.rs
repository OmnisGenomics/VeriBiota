//! Conservative binary64 filters. None means run the original exact plan.
use super::{Node,Op,Plan,Q,Test};
use num_traits::ToPrimitive;

// Only enter the hardware path with gradual underflow, default rounding
// and masked exceptions. Other targets retain the integer implementation.
#[inline]
pub(super) fn enabled() -> bool {
    #[cfg(target_arch="x86_64")]
    {
        #[allow(deprecated)]
        let csr = unsafe { std::arch::x86_64::_mm_getcsr() };
        csr & 0xffc0 == 0x1f80
    }
    #[cfg(not(target_arch="x86_64"))]
    { false }
}

#[derive(Clone, Copy)]
pub(super) struct Range(f64,f64,u64);

impl Range {
    // Account for the original unreduced rational size bound even if
    // the real result is tiny. One adjacent value covers each rounding.
    fn outward(lo:f64,hi:f64,bits:u64) -> Option<Self> {
        if bits>65536 || !lo.is_finite() || !hi.is_finite() { return None }
        let (lo,hi)=(lo.next_down(),hi.next_up());
        (lo.is_finite() && hi.is_finite()).then_some(Self(lo,hi,bits))
    }

    fn product(self,b:Self,div:bool) -> Option<Self> {
        if div && b.0<=0. && b.1>=0. { return None }
        let op=|x:f64,y:f64| if div {x/y} else {x*y};
        let (p,q,r,s)=(op(self.0,b.0),op(self.0,b.1),op(self.1,b.0),op(self.1,b.1));
        Self::outward(p.min(q).min(r.min(s)),p.max(q).max(r.max(s)),self.2+b.2)
    }
}

impl Node {
    fn range(&self,v:&[f64],cache:&mut [Option<Range>]) -> Option<Range> {
        use Node::*;
        match self {
            Input(i) => Some(Range(v[*i],v[*i],1075)),
            Constant(Q(n,d)) => {
                let bits=n.bits().max(d.bits());
                if bits>53 { return None }
                let (n,d)=(n.to_i64()? as f64,d.to_u64()? as f64);
                if d==1. { Some(Range(n,n,bits)) } else { Range::outward(n/d,n/d,bits) }
            }
            Memo(i,a) => {
                if let Some(x)=cache[*i] { return Some(x) }
                let x=a.range(v,cache)?;
                cache[*i]=Some(x);
                Some(x)
            }
            Neg(a) => { let x=a.range(v,cache)?; Some(Range(-x.1,-x.0,x.2)) }
            Abs(a) => {
                let x=a.range(v,cache)?;
                Some(Range(x.0.max(-x.1).max(0.),x.1.max(-x.0),x.2))
            }
            Power(a,p) => {
                let x=a.range(v,cache)?;
                if *p==0 || x.2*(*p as u64)>65536 { return None }
                let mut result=x;
                for _ in 1..*p { result=result.product(x,false)?; }
                Some(result)
            }
            Pair(op,a,b) => {
                let x=a.range(v,cache)?;
                let y=b.range(v,cache)?;
                match op {
                    Op::Add => Range::outward(x.0+y.0,x.1+y.1,x.2+y.2+1),
                    Op::Sub => Range::outward(x.0-y.1,x.1-y.0,x.2+y.2+1),
                    Op::Mul => x.product(y,false),
                    Op::Div => x.product(y,true),
                    Op::Min => Some(Range(x.0.min(y.0),x.1.min(y.1),x.2.max(y.2))),
                    Op::Max => Some(Range(x.0.max(y.0),x.1.max(y.1),x.2.max(y.2))),
                    Op::Pow => None,
                }
            }
            _ => None,
        }
    }
}

impl Plan {
    pub(super) fn filter(&self,v:&[f64],cache:&mut Vec<Option<Range>>) -> Option<bool> {
        if self.3 { return None }
        cache.resize(self.4,None);
        let x=self.0.range(v,cache)?;
        let y=self.2.range(v,cache)?;
        if x.1<y.0 { Some(self.1.matches(std::cmp::Ordering::Less)) }
        else if x.0>y.1 { Some(self.1.matches(std::cmp::Ordering::Greater)) }
        else { None }
    }
}

// Vectorizable runs of (input - input)^2 <= positive constant.
// Bracket the exact radius once using ordered binary64 bit patterns.
// The subtracted value is rounded monotonically. Strict separation
// from a representable bound therefore settles the exact comparison.
pub(super) struct Squares {
    a:usize,b:usize,n:usize,limit:Q,lo:f64,hi:f64,
}

impl Squares {
    pub(super) fn collect(runs:&mut Vec<Self>,p:&Plan) -> bool {
        let (Node::Power(inner,2),Test::Le,Node::Constant(limit))=(&p.0,p.1,&p.2) else {return false};
        let Node::Pair(Op::Sub,x,y)=inner.as_ref() else {return false};
        let (Node::Input(a),Node::Input(b))=(x.as_ref(),y.as_ref()) else {return false};
        if limit.0<=num_bigint::BigInt::from(0) || limit.0.bits().max(limit.1.bits())>53 {return false}
        if let Some(r)=runs.last_mut() {
            if r.a+r.n==*a && r.b+r.n==*b && r.limit==*limit {r.n+=1;return true}
        }
        // For a <=53-bit positive numerator and denominator the square
        // root lies between 2^-27 and 2^27. Only integer arithmetic here.
        let (mut l,mut h)=(0.000000001f64.to_bits(),1e9f64.to_bits());
        while h-l>1 {
            let m=l+(h-l)/2;
            let Q(n,d)=Q::binary(f64::from_bits(m));
            match Q(&n*&n,&d*&d).cmp(limit) {
                std::cmp::Ordering::Less => l=m,
                std::cmp::Ordering::Greater => h=m,
                std::cmp::Ordering::Equal => {l=m;h=m;break}
            }
        }
        runs.push(Self{a:*a,b:*b,n:1,limit:limit.clone(),lo:f64::from_bits(l),hi:f64::from_bits(h)});
        true
    }

    fn exact(&self,x:f64,y:f64) -> bool {
        let Q(a,b)=Q::binary(x);
        let Q(c,d)=Q::binary(y);
        let n=a*&d-c*&b;
        let den=b*d;
        Q(&n*&n,&den*&den).cmp(&self.limit).is_le()
    }

    fn lane(&self,x:f64,y:f64) -> bool {
        let delta=(x-y).abs();
        if delta<self.lo {true}
        else if delta>self.hi {false}
        else {self.exact(x,y)}
    }

    pub(super) fn passes(&self,v:&[f64],fast:bool) -> bool {
        let a=&v[self.a..self.a+self.n];
        let b=&v[self.b..self.b+self.n];
        if !fast {return a.iter().zip(b).all(|(&x,&y)|self.exact(x,y))}
        #[cfg(target_arch="x86_64")]
        if self.n>=4 && std::is_x86_feature_detected!("avx2") {
            return unsafe { self.vector(a,b) }
        }
        a.iter().zip(b).all(|(&x,&y)|self.lane(x,y))
    }

    #[cfg(target_arch="x86_64")]
    #[target_feature(enable="avx2")]
    unsafe fn vector(&self,a:&[f64],b:&[f64]) -> bool {
        use std::arch::x86_64::*;
        let low=_mm256_set1_pd(self.lo);
        let high=_mm256_set1_pd(self.hi);
        let sign=_mm256_set1_pd(-0.0);
        let mut i=0;
        while i+4<=self.n {
            let x=_mm256_loadu_pd(a.as_ptr().add(i));
            let y=_mm256_loadu_pd(b.as_ptr().add(i));
            let d=_mm256_andnot_pd(sign,_mm256_sub_pd(x,y));
            let mut mask=_mm256_movemask_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(d,low));
            if mask!=0 {
                if _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_GT_OQ>(d,high))!=0 {return false}
                while mask!=0 {
                    let j=i+mask.trailing_zeros() as usize;
                    if !self.exact(a[j],b[j]) {return false}
                    mask &= mask-1;
                }
            }
            i+=4;
        }
        a[i..].iter().zip(&b[i..]).all(|(&x,&y)|self.lane(x,y))
    }
}
