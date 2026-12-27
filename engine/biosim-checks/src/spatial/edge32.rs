//! Opt-in ten-plane replay for local expressions on full endpoint grids.
//! Other layouts retain the existing validated replay path.
use super::{Spatial,Op,Law,Backend};
use anyhow::{ensure,Result};
use std::arch::x86_64::*;

mod compiled;
mod power;
pub use power::ordered_power_v1;
use compiled::Tape;

enum Instruction {
    Read(usize),
    Constant(f64),
    Field(Vec<f64>),
    Add, Sub, Mul, Div, Power(i32),
}
struct Rate {
    program:Vec<Instruction>,
    changes:Vec<(usize,f64)>,
    reversible:bool,
}

impl Rate {
    // Spatial::build has already validated stack depth, domains, addresses
    // and work limits. Verify that expanded laws have a common local layout.
    fn lower(block:&[Law],n:usize)->Option<Self> {
        let first=block.first()?;
        let shared=block.len()==1;
        if block.iter().any(|r|r.ops.len()!=first.ops.len() || r.outputs.len()!=first.outputs.len()
            || r.reversible!=first.reversible || r.span!=if shared {n}else{1}) {return None;}
        let mut program=Vec::new();
        for (index,op) in first.ops.iter().enumerate() {
            let code=match *op {
                Op::Read(base)=>{
                    if base%n!=0 || block.iter().enumerate().any(|(i,r)|
                        !matches!(r.ops[index],Op::Read(j) if j==base+i)){return None;}
                    Instruction::Read(base/n)
                }
                Op::Const(v)=>{
                    let mut values=Vec::new();
                    for r in block {
                        let Op::Const(x)=r.ops[index] else{return None};
                        values.push(x);
                    }
                    if values.iter().all(|x|x.to_bits()==v.to_bits()) {Instruction::Constant(v)}
                    else {Instruction::Field(values)}
                }
                other=>{
                    if block.iter().any(|r|match (other,r.ops[index]) {
                        (Op::Pow(a),Op::Pow(b))=>a!=b,
                        (Op::Add,Op::Add)|(Op::Sub,Op::Sub)|(Op::Mul,Op::Mul)|(Op::Div,Op::Div)=>false,
                        _=>true
                    }) {return None;}
                    match other {
                        Op::Add=>Instruction::Add,Op::Sub=>Instruction::Sub,
                        Op::Mul=>Instruction::Mul,Op::Div=>Instruction::Div,
                        Op::Pow(k)=>Instruction::Power(k),_=>return None
                    }
                }
            };
            program.push(code);
        }
        let mut changes=Vec::new();
        for (index,&(base,c)) in first.outputs.iter().enumerate() {
            if base%n!=0 || block.iter().enumerate().any(|(i,r)|r.outputs[index]!=(base+i,c)){return None;}
            changes.push((base/n,c));
        }
        Some(Self{program,changes,reversible:first.reversible})
    }
}

struct Kernel {
    bulk:bool, dims:[usize;3], factors:Vec<f64>, rates:Vec<Rate>,
    compiled:Option<Vec<Tape>>, slots:Vec<[f64;64]>,
    state:Vec<f64>, ring:Vec<f64>, next:Vec<f64>,
}

impl Kernel {
    fn compile(p:&Spatial, optimize:bool)->Option<Self>{
        if !is_x86_feature_detected!("avx2") || p.backend==Backend::Portable ||
            p.grids.is_empty() || p.grids.len()!=p.lengths.len() || !p.edges.is_empty()
            || !p.inactive.is_empty() || p.tile!=0 || p.reference.is_some(){return None;}
        let dims=p.grids[0].dims;
        let n=dims.iter().product::<usize>();
        if dims[0]<10 || p.grids.iter().enumerate().any(|(i,g)|
            g.offset!=i*n || p.lengths[i]!=n || g.dims!=dims){return None;}
        let mut rest=p.laws.as_slice();
        let mut rates=Vec::new();
        while let Some(r)=rest.first(){
            let size=if r.span==n {1}else{n};
            rates.push(Rate::lower(rest.get(..size)?,n)?);
            rest=&rest[size..];
        }
        let compiled=if optimize && dims[1]*dims[2]>=64 {
            Some(rates.iter().map(Tape::build).collect::<Option<Vec<_>>>()?)
        }else{None};
        let slots=if compiled.is_some(){vec![[0.;64];40]}else{Vec::new()};
        Some(Self{bulk:false,compiled,slots,dims,rates,factors:p.grids.iter().map(|g|g.factor).collect(),
            state:p.initial.clone(),ring:vec![0.;10*dims[1]*dims[2]*p.grids.len()],
            next:vec![0.;p.initial.len()]})
    }
    fn run(&mut self,p:&Spatial,mut visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        self.state.copy_from_slice(&p.initial);
        if !visit(0,&self.state){return Some(false);}
        let z=self.dims[0];
        for (frame,&(steps,h)) in p.steps.iter().enumerate(){
            for _ in 0..steps {
                if self.bulk {
                    // The complete intermediate was allocated at plan time.
                    // All planes retain their original reflecting boundaries.
                    unsafe {
                        plane::<true>(&self.state,&mut self.ring,None,self.dims,0,z,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        plane::<true>(&self.ring,&mut self.next,Some(&self.state),self.dims,0,z,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                    }
                    std::mem::swap(&mut self.state,&mut self.next);
                    continue;
                }
                let mut filled=0;
                for start in (0..z).step_by(8){
                    let stop=(start+8).min(z);
                    let limit=(stop+1).min(z);
                    // AVX2 was checked at compilation. The ten-plane circular
                    // intermediate retains both neighbors of every second stage.
                    unsafe {
                        for k in filled..limit {
                            plane::<false>(&self.state,&mut self.ring,None,self.dims,k,z,10,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        }
                        filled=limit;
                        for k in start..stop {
                            plane::<false>(&self.ring,&mut self.next,Some(&self.state),self.dims,k,10,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        }
                    }
                }
                std::mem::swap(&mut self.state,&mut self.next);
            }
            if !visit(frame+1,&self.state){return Some(false);}
        }
        Some(true)
    }
}

/// Reusable, single-owner candidate. Construction validates the unchanged
/// model schema. No stored reference history or caller-owned pointers.
pub struct EdgeReplay { plan:Spatial, kernel:Option<Kernel> }

impl EdgeReplay {
    pub fn from_json(data:&[u8])->Result<Self>{
        ensure!(!data.is_empty() && data.len()<=64*1024*1024,"model size");
        let model:super::Model=serde_json::from_slice(data)?;
        ensure!(!model.cache_reference,"live replay requires cache_reference=false");
        Ok(Self::new(Spatial::build(model)?))
    }
    pub(super) fn new(plan:Spatial)->Self{
        let kernel=Kernel::compile(&plan,false);
        Self{plan,kernel}
    }
    /// Opt in to the blocked expression compiler. Small planes use Edge32.
    pub fn from_json_compiled(data:&[u8])->Result<Self>{
        ensure!(!data.is_empty() && data.len()<=64*1024*1024,"model size");
        let model:super::Model=serde_json::from_slice(data)?;
        ensure!(!model.cache_reference,"live replay requires cache_reference=false");
        Ok(Self::compiled(Spatial::build(model)?))
    }
    pub(super) fn compiled(plan:Spatial)->Self{
        let kernel=Kernel::compile(&plan,true);
        Self{plan,kernel}
    }
    /// Explicit ORDERED_POWER_V1 opt-in. Reject unsupported plans so that
    /// fallback can never silently switch arithmetic contracts.
    pub fn from_json_ordered_v1(data:&[u8])->Result<Self>{
        let mut replay=Self::from_json_compiled(data)?;
        replay.enable_ordered_v1()?;
        Ok(replay)
    }
    pub(super) fn enable_ordered_v1(&mut self)->Result<()> {
        let tapes=self.kernel.as_mut().and_then(|k|k.compiled.as_mut())
            .ok_or_else(||anyhow::anyhow!("ordered v1 requires compiled replay"))?;
        for tape in tapes { tape.use_ordered_powers(); }
        Ok(())
    }
    /// Ordered v1 with common subexpression reuse inside each rate.
    pub fn from_json_shared_v1(data:&[u8])->Result<Self>{
        let mut replay=Self::from_json_ordered_v1(data)?;
        replay.share_terms();
        Ok(replay)
    }
    pub(super) fn share_terms(&mut self) {
        if let Some(kernel)=&mut self.kernel {
            if let Some(tapes)=&mut kernel.compiled {
                // Bound each of the three field buffers to 32 KiB on
                // the whole-volume route, independent of expression identity.
                if kernel.state.len()<=4096 {
                    kernel.ring.resize(kernel.state.len(),0.);
                    kernel.bulk=true;
                }
                for (rate,tape) in kernel.rates.iter().zip(tapes) {tape.share(rate);}
            }
        }
    }
    pub fn uses_compiler(&self)->bool{
        self.kernel.as_ref().is_some_and(|k|k.compiled.is_some())
    }
    #[cfg(test)]
    pub(super) fn original(&self)->&Spatial{&self.plan}
    pub fn accelerated(&self)->bool{self.kernel.is_some()}
    /// None indicates undefined arithmetic. A false callback stops replay.
    pub fn drive(&mut self,visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        match &mut self.kernel {
            Some(k)=>k.run(&self.plan,visit),
            None=>self.plan.drive(visit),
        }
    }
    /// One contiguous frame-major slice per species, in model order.
    pub fn verify(&mut self,history:&[&[f64]])->Option<bool>{
        let frames=self.plan.steps.len()+1;
        if history.len()!=self.plan.lengths.len() ||
            history.iter().zip(&self.plan.lengths).any(|(a,&len)|a.len()!=len*frames){return Some(false);}
        if self.kernel.is_none(){return self.plan.verify(history);}
        let n=self.plan.lengths[0];
        let mut bad=false;
        let defined=self.drive(|frame,state|{
            for (a,expected) in history.iter().zip(state.chunks_exact(n)){
                for (&x,&v) in expected.iter().zip(&a[frame*n..(frame+1)*n]){
                    bad|=!((v>=0.) & ((v-x).abs()<=1e-10));
                }
            }
            true
        })?;
        Some(defined && !bad)
    }
}

// Evaluate 32 sites per instruction. Tail padding repeats a real site so
// that a partial block cannot introduce a spurious divide-by-zero.
const LANES:usize=32;
type Block=[f64;LANES];
#[inline]
fn read_block(values:&[f64],len:usize)->Block{
    let mut b=[values[0];LANES];
    b[..len].copy_from_slice(&values[..len]);
    b
}
#[target_feature(enable="avx2")]
unsafe fn plane<const FULL:bool>(a:&[f64],out:&mut[f64],original:Option<&[f64]>,
    [z,y,x]:[usize;3],k:usize,input:usize,output:usize,h:f64,factors:&[f64],rates:&[Rate],tapes:Option<&[Tape]>,slots:&mut [[f64;64]])->Option<()>{
    let size=x*y;
    let count=if FULL {z}else{1};
    for k in k..k+count {
    let pos=(k%input)*size;
    let dst=(k%output)*size;
    let up=if k==0 {1}else{k-1};
    let down=if k+1==z {z-2}else{k+1};
    for (j,&factor) in factors.iter().enumerate(){
        let origin=j*input*size;
        let base=origin+pos;
        for row in 0..y {
            let b=base+row*x;
            let l=if row==0 {b+x}else{b-x};
            let r=if row+1==y {b-x}else{b+x};
            let u=origin+(up%input)*size+row*x;
            let v=origin+(down%input)*size+row*x;
            let target=j*output*size+dst+row*x;
            let mut i=0;
            if x%4==0 || (tapes.is_some() && x>=4) {
                // Loads span exactly four columns. Permute the boundary
                // neighbor instead of touching storage outside the row.
                while i<x {
                    // Overwrite the shared lanes with identical derivatives.
                    i=i.min(x-4);
                    let load=|offset:usize|_mm256_loadu_pd(a.as_ptr().add(offset+i));
                    let center=load(b);
                    let left=if i==0 {_mm256_permute4x64_pd::<0b10_01_00_01>(center)}else{load(b-1)};
                    let right=if i+4==x {_mm256_permute4x64_pd::<0b10_11_10_01>(center)}else{load(b+1)};
                    let sum=_mm256_add_pd(_mm256_add_pd(_mm256_add_pd(left,right),_mm256_add_pd(load(l),load(r))),_mm256_add_pd(load(u),load(v)));
                    let lap=_mm256_sub_pd(sum,_mm256_mul_pd(_mm256_set1_pd(6.),center));
                    _mm256_storeu_pd(out.as_mut_ptr().add(target+i),_mm256_mul_pd(_mm256_set1_pd(factor),lap));
                    i+=4;
                }
            }else{
                for i in 0..x {
                    let left=if i==0 {1}else{i-1};
                    let right=if i+1==x {x-2}else{i+1};
                    out[target+i]=factor*((a[b+left]+a[b+right])+(a[l+i]+a[r+i])+(a[u+i]+a[v+i])-6.*a[b+i]);
                }
            }
        }
    }
    }
    // Diffusion has filled the whole destination range. Treat a full
    // volume as one long site span for pointwise rates and RK2 only.
    let (size,input,output)=if FULL {(size*z,1,1)}else{(size,input,output)};
    let pos=(k%input)*size;
    let dst=(k%output)*size;
    if let Some(tapes)=tapes {
        for (rate,tape) in rates.iter().zip(tapes) {
            tape.apply(rate,a,out,size,pos,dst,k,input,output,slots)?;
        }
    }else{
    let mut stack=[[0.;LANES];32];
    for rate in rates {
        for offset in (0..size).step_by(LANES){
            let len=(size-offset).min(LANES);
            let mut sp=0;
            let mut invalid=false;
            for code in &rate.program {
                use Instruction::*;
                match code {
                    Read(j)=>{stack[sp]=read_block(&a[j*input*size+pos+offset..],len);sp+=1;}
                    Constant(c)=>{stack[sp]=[*c;LANES];sp+=1;}
                    Field(v)=>{stack[sp]=read_block(&v[k*size+offset..],len);sp+=1;}
                    Power(power)=>{
                        for t in &mut stack[sp-1] {
                            *t=t.powi(*power);
                            invalid|= !t.is_finite();
                        }
                    }
                    _=>{
                        sp-=1;
                        let (low,high)=stack.split_at_mut(sp);
                        let x=&mut low[sp-1];
                        let y=&high[0];
                        macro_rules! binary {
                            ($op:tt)=>{for i in 0..LANES{
                                x[i]=x[i] $op y[i];
                                invalid |= !x[i].is_finite();
                            }}
                        }
                        match code {Add=>binary!(+),Sub=>binary!(-),Mul=>binary!(*),Div=>binary!(/),_=>unreachable!()}
                    }
                }
            }
            if !rate.reversible {for &x in &stack[0] {invalid|=x<0.;}}
            if invalid{return None;}
            for &(j,c) in &rate.changes {
                let start=j*output*size+dst+offset;
                for (d,&v) in out[start..start+len].iter_mut().zip(&stack[0]){*d+=c*v;}
            }
        }
    }
    }
    let mut bad=false;
    for j in 0..factors.len() {
        let start=j*output*size+dst;
        let base=j*input*size+pos;
        let d=&mut out[start..start+size];
        let src=&a[base..base+size];
        if let Some(old)=original {
            let prev=&old[start..start+size];
            for i in 0..size {
                let value=src[i]+h*d[i];
                bad|= !(value>=0.) | !value.is_finite();
                d[i]=0.5*(prev[i]+value);
                bad|= !d[i].is_finite();
            }
        }else{
            for i in 0..size {
                d[i]=src[i]+h*d[i];
                bad|= !(d[i]>=0.) | !d[i].is_finite();
            }
        }
    }
    (!bad).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample(x:usize,formula:&str)->serde_json::Value {
        let n=13*3*x;
        json!({"version":1,"shape":[13,3,x],"spacing":[1,1,1],"endpoint":true,
        "labels":vec![1;n],"volumes":{"v":1},"interfaces":{},
        "parameters":{"k":(0..n).map(|i|0.1+(i%13) as f64/128.).collect::<Vec<_>>(),"q":0.25},
        "species":[{"name":"a","domain":"v","diffusion":0.1,
        "initial":(0..n).map(|i|0.3+(i%7) as f64/20.).collect::<Vec<_>>() }],
        "times":[0,0.01,0.03],"max_step":0.005,
        "reactions":[{"domain":"v","formula":formula,"changes":{"a":-1},"reversible":false}]})
    }
    fn check(v:serde_json::Value,eligible:bool){
        let mut r=EdgeReplay::from_json(&serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(r.accelerated(),eligible && is_x86_feature_detected!("avx2"));
        let mut history=Vec::new();
        assert_eq!(r.plan.drive(|_,state|{history.extend_from_slice(state);true}),Some(true));
        assert_eq!(r.verify(&[&history]),Some(true));
        assert_eq!(r.verify(&[&history[1..]]),Some(false));
        assert_eq!(r.verify(&[]),Some(false));
        let last=history.len()-1;
        history[last]+=1e-6;
        assert_eq!(r.verify(&[&history]),Some(false));
        history[last]=f64::NAN;
        assert_eq!(r.verify(&[&history]),Some(false));
    }
    #[test]
    fn single_store_volume_crossover() {
        if !is_x86_feature_detected!("avx2"){return;}
        for width in [22,23,32,103,104,105,129] {
            let mut model=sample(width,"k*(q*a)^5/(q+(q*a)^5)");
            model["reactions"].as_array_mut().unwrap().push(json!({
                "domain":"v","formula":"q*a","changes":{"a":1},"reversible":false
            }));
            let data=serde_json::to_vec(&model).unwrap();
            let mut replay=EdgeReplay::from_json_shared_v1(&data).unwrap();
            assert_eq!(replay.kernel.as_ref().unwrap().bulk,width*39<=4096);
            let mut ws=replay.workspace050().unwrap();
            let mut reference=Vec::new();
            assert_eq!(replay.drive(|_,s|{reference.extend(s.iter().map(|v|v.to_bits()));true}),Some(true));
            for _ in 0..2 {
                let mut got=Vec::new();
                assert_eq!(replay.drive051(&mut ws,|_,s|{got.extend(s.iter().map(|v|v.to_bits()));true}),Some(true));
                assert_eq!(got,reference);
            }
            assert_eq!(replay.drive051(&mut ws,|i,_|i==0),Some(false));
        }
    }
    #[test]
    fn whole_volume_matches_plane_replay(){
        if !is_x86_feature_detected!("avx2"){return;}
        for width in [23,29,104,105,129] {
            let model=sample(width,"k*(q*a)^5/(q+(q*a)^5)");
            let bytes=serde_json::to_vec(&model).unwrap();
            let mut a=EdgeReplay::from_json_ordered_v1(&bytes).unwrap();
            let mut b=EdgeReplay::from_json_shared_v1(&bytes).unwrap();
            assert_eq!(b.kernel.as_ref().unwrap().bulk,width*13*3<=4096);
            let mut expected=Vec::new();
            assert_eq!(a.drive(|_,s|{expected.extend(s.iter().map(|v|v.to_bits()));true}),Some(true));
            let mut actual=Vec::new();
            assert_eq!(b.drive(|_,s|{actual.extend(s.iter().map(|v|v.to_bits()));true}),Some(true));
            assert_eq!(actual,expected);
        }
    }
    #[test]
    fn compiled_differential(){
        for i in 1..=32 {
            for expr in [format!("k*(a^{}+q)/(q+a)-k*q*q/(q+a)",i), "k".into(), "a".into(), "q".into()] {
                let mut v=sample(i+2,&expr);
                let n=13*32*(i+2);
                v["shape"][1]=json!(32);
                v["labels"]=json!(vec![1;n]);
                v["species"][0]["initial"]=json!((0..n).map(|j|0.3+(j%7) as f64/20.).collect::<Vec<_>>());
                v["parameters"]["k"]=json!((0..n).map(|j|0.1+(j%13) as f64/128.).collect::<Vec<_>>());
                let mut r=EdgeReplay::from_json_compiled(&serde_json::to_vec(&v).unwrap()).unwrap();
                assert_eq!(r.uses_compiler(),is_x86_feature_detected!("avx2"));
                let mut history=Vec::new();
                assert_eq!(r.plan.drive(|_,state|{ history.extend_from_slice(state);true }),Some(true));
                assert_eq!(r.verify(&[&history]),Some(true));
                history[n+63]=f64::INFINITY;
                assert_eq!(r.verify(&[&history]),Some(false));
            }
        }
        for expr in ["k/(a-a)","(a-a)-k","k/((a-a)/(a-a))","k/((a*q)^32)^32"] {
            let mut r=EdgeReplay::from_json_compiled(&serde_json::to_vec(&sample(23,expr)).unwrap()).unwrap();
            assert_eq!(r.drive(|_,_|true),None);
        }
    }
    #[test]
    fn powers_and_partial_blocks(){
        for i in 1..=32 {
            check(sample(i+1,&format!("k*(a^{}+q)/(q+a)-k*q*q/(q+a)",i)),true);
        }
    }
    #[test]
    fn fallback_and_domain_errors(){
        let mut v=sample(9,"k*a");
        v["volumes"]["other"]=json!(2);
        v["labels"][0]=json!(2);
        check(v,false);
        let mut v=sample(9,"k*a");
        v["backend"]=json!("portable");
        check(v,false);
        for expr in ["k/(a-a)","(a-a)-k","k/((a-a)/(a-a))"] {
            let mut r=EdgeReplay::from_json(&serde_json::to_vec(&sample(9,expr)).unwrap()).unwrap();
            assert_eq!(r.plan.drive(|_,_|true),None);
            assert_eq!(r.drive(|_,_|true),None);
        }
        for expr in ["no_such_name","a^33","a+","a^0"] {
            assert!(EdgeReplay::from_json(&serde_json::to_vec(&sample(9,expr)).unwrap()).is_err());
        }
    }
}

#[cfg(test)]
mod study041;

#[cfg(test)]
mod study050;
#[cfg(test)]
pub(super) use study050::Workspace;

#[cfg(test)]
pub(super) use compiled::{fuse060,hits060};
