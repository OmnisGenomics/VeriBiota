//! Public synthetic workload. No Studio dependency.
use super::Spatial;
use serde_json::json;
use sha2::{Digest,Sha256};
use std::{time::Instant,io::{Write,BufWriter},fs::File};

#[cfg(target_os="linux")]
fn cpu()->u64 {
    extern "C" { fn clock_gettime(id:i32,t:*mut i64)->i32; }
    let mut t=[0i64;2];
    assert_eq!(unsafe{clock_gettime(2,t.as_mut_ptr())},0);
    (t[0]*1_000_000_000+t[1]) as u64
}
#[cfg(windows)]
fn cpu()->u64 {
    #[link(name="kernel32")]
    extern "system" {
        fn GetCurrentProcess()->isize;
        fn GetProcessTimes(h:isize,a:*mut u64,b:*mut u64,k:*mut u64,u:*mut u64)->i32;
    }
    let (mut a,mut b,mut k,mut u)=(0,0,0,0);
    unsafe{assert_ne!(GetProcessTimes(GetCurrentProcess(),&mut a,&mut b,&mut k,&mut u),0);}
    (k+u)*100
}
#[cfg(not(any(windows,target_os="linux")))]
fn cpu()->u64 { panic!("requires Linux or Windows") }

// Independent endpoint stencil and competing first-order fluxes.
fn stage(a:&[f64],out:&mut[f64],[z,y,x]:[usize;3],fields:usize){
    let plane=x*y;
    let n=plane*z;
    for f in 0..fields {
        for k in 0..z {
            for j in 0..y {
                let m=f*n+k*plane+j*x;
                let up=if k==0 {m+plane}else{m-plane};
                let down=if k+1==z {m-plane}else{m+plane};
                let left=if j==0 {m+x}else{m-x};
                let right=if j+1==y {m-x}else{m+x};
                let row=&a[m..m+x];
                let dst=&mut out[m..m+x];
                for i in 0..x {
                    let h=row[if i==0 {1}else{i-1}]+row[if i+1==x {x-2}else{i+1}];
                    let lap=h+(a[left+i]+a[right+i])+(a[up+i]+a[down+i])-6.*row[i];
                    dst[i]=0.25*lap;
                }
            }
        }
    }
    if fields==3 {
        for i in 0..n {
            let p=0.5*a[i];
            let q=0.25*a[i];
            out[i]-=p;
            out[i]-=q;
            out[n+i]+=p;
            out[2*n+i]+=q;
        }
    }
    for (v,&base) in out.iter_mut().zip(a){ *v=base+*v/256.; }
}

#[target_feature(enable="avx2")]
unsafe fn stage2(a:&[f64],out:&mut[f64],[z,y,x]:[usize;3],fields:usize){
    let plane=x*y;
    let n=plane*z;
    for f in 0..fields {
        for k in 0..z {
            for j in 0..y {
                let m=f*n+k*plane+j*x;
                let up=if k==0 {m+plane}else{m-plane};
                let down=if k+1==z {m-plane}else{m+plane};
                let left=if j==0 {m+x}else{m-x};
                let right=if j+1==y {m-x}else{m+x};
                let row=&a[m..m+x];
                let dst=&mut out[m..m+x];
                for i in 0..x {
                    let h=row[if i==0 {1}else{i-1}]+row[if i+1==x {x-2}else{i+1}];
                    let lap=h+(a[left+i]+a[right+i])+(a[up+i]+a[down+i])-6.*row[i];
                    dst[i]=0.25*lap;
                }
            }
        }
    }
    if fields==3 {
        for i in 0..n {
            let p=0.5*a[i];
            let q=0.25*a[i];
            out[i]-=p;
            out[i]-=q;
            out[n+i]+=p;
            out[2*n+i]+=q;
        }
    }
    for (v,&base) in out.iter_mut().zip(a){ *v=base+*v/256.; }
}


#[target_feature(enable="avx512f")]
unsafe fn stage5(a:&[f64],out:&mut[f64],[z,y,x]:[usize;3],fields:usize){
    let plane=x*y;
    let n=plane*z;
    for f in 0..fields {
        for k in 0..z {
            for j in 0..y {
                let m=f*n+k*plane+j*x;
                let up=if k==0 {m+plane}else{m-plane};
                let down=if k+1==z {m-plane}else{m+plane};
                let left=if j==0 {m+x}else{m-x};
                let right=if j+1==y {m-x}else{m+x};
                let row=&a[m..m+x];
                let dst=&mut out[m..m+x];
                for i in 0..x {
                    let h=row[if i==0 {1}else{i-1}]+row[if i+1==x {x-2}else{i+1}];
                    let lap=h+(a[left+i]+a[right+i])+(a[up+i]+a[down+i])-6.*row[i];
                    dst[i]=0.25*lap;
                }
            }
        }
    }
    if fields==3 {
        for i in 0..n {
            let p=0.5*a[i];
            let q=0.25*a[i];
            out[i]-=p;
            out[i]-=q;
            out[n+i]+=p;
            out[2*n+i]+=q;
        }
    }
    for (v,&base) in out.iter_mut().zip(a){ *v=base+*v/256.; }
}


// Benchmark-only specialization for the two frozen dense graphs.
// The ordinary planner remains the source of coefficients and validation.
use std::arch::x86_64::*;
struct Replay {
    state:Vec<f64>, mid:Vec<f64>, next:Vec<f64>,
    shape:[usize;3], fields:usize, rates:[f64;2],
}
impl Replay {
    fn new(p:&Spatial)->Self {
        let shape=p.grids[0].dims;
        let fields=p.grids.len();
        let n=shape.iter().product::<usize>();
        let terms=&p.dense.as_ref().unwrap().terms;
        assert!(shape[0]>=3 && shape[1]>=2 && shape[2]>=6);
        assert!(p.grids.iter().all(|g|g.factor==0.25 && g.dims==shape));
        assert!(p.steps.len()==32 && p.steps.iter().all(|&s|s==(1,1./256.)));
        let mut rates=[0.;2];
        if fields==3 {
            assert_eq!(terms[0].len(),2);
            for i in 0..2 {
                let t=terms[0][i];
                assert_eq!(terms[i+1].len(),1);
                let u=terms[i+1][0];
                assert!(t.src==0 && u.src==0 && !t.reversible && !u.reversible &&
                    t.scale== -1. && u.scale==1. && t.k==u.k && t.k>=0.);
                rates[i]=t.k;
            }
        }else{assert!(fields==1 && terms[0].is_empty());}
        assert_eq!(p.initial.len(),n*fields);
        assert!(p.initial.iter().all(|x|x.is_finite() && *x>=0.));
        Self{state:vec![0.;n*fields],mid:vec![0.;n*fields],next:vec![0.;n*fields],shape,fields,rates}
    }
    fn run(&mut self,p:&Spatial,kind:usize,mut visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        if kind<4 {return p.drive(visit);}
        self.state.copy_from_slice(&p.initial);
        if !visit(0,&self.state){return Some(false);}
        for frame in 1..=32 {
            let ok=unsafe{match (self.fields,kind) {
                (1,4)=>self.step::<1,false,false>(),
                (1,5)=>self.step::<1,true,false>(),
                (1,6)=>self.step::<1,false,true>(),
                (1,7)=>self.step::<1,true,true>(),
                (3,4)=>self.step::<3,false,false>(),
                (3,5)=>self.step::<3,true,false>(),
                (3,6)=>self.step::<3,false,true>(),
                (3,7)=>self.step::<3,true,true>(),
                _=>unreachable!()
            }};
            if !ok {return None;}
            if !visit(frame,&self.state){return Some(false);}
        }
        Some(true)
    }
    #[target_feature(enable="avx2")]
    unsafe fn step<const F:usize,const RING:bool,const AVG:bool>(&mut self)->bool {
        let depth=self.shape[0];
        let tmp=if RING {3}else{depth};
        let mut bad=0;
        if RING {
            // Stage two of plane k needs stage one of k-1,k,k+1.
            for k in 0..depth {
                bad|=plane::<F,false>(&self.state,&mut self.mid,&[],self.shape,k,depth,tmp,self.rates);
                if k>0 {
                    bad|=plane::<F,AVG>(&self.mid,&mut self.next,&self.state,self.shape,k-1,tmp,depth,self.rates);
                }
            }
            bad|=plane::<F,AVG>(&self.mid,&mut self.next,&self.state,self.shape,depth-1,tmp,depth,self.rates);
        }else{
            for k in 0..depth {
                bad|=plane::<F,false>(&self.state,&mut self.mid,&[],self.shape,k,depth,tmp,self.rates);
            }
            for k in 0..depth {
                bad|=plane::<F,AVG>(&self.mid,&mut self.next,&self.state,self.shape,k,tmp,depth,self.rates);
            }
        }
        if AVG {std::mem::swap(&mut self.state,&mut self.next);}
        else {
            for (a,b) in self.state.iter_mut().zip(&self.next){*a=(*a+*b)*0.5;}
        }
        bad==0 && (AVG || self.state.iter().all(|v|v.is_finite()))
    }
}

// Each interior load covers four cells including the final overlapping
// vector starting at x-5. Reflecting boundaries are handled separately.
#[target_feature(enable="avx2")]
unsafe fn plane<const F:usize,const AVG:bool>(
    a:&[f64],out:&mut[f64],original:&[f64],[z,y,x]:[usize;3],k:usize,
    input:usize,output:usize,rate:[f64;2]
)->i32 {
    let size=x*y;
    let stride=input*size;
    let dest_stride=output*size;
    let up=if k==0 {1}else{k-1};
    let down=if k+1==z {z-2}else{k+1};
    let mut bad=0;
    for row in 0..y {
        let b=(k%input)*size+row*x;
        let dst=(k%output)*size+row*x;
        let l=if row==0 {b+x}else{b-x};
        let r=if row+1==y {b-x}else{b+x};
        let u=(up%input)*size+row*x;
        let v=(down%input)*size+row*x;
        let mut i=1;
        loop {
            let load=|j:usize| _mm256_loadu_pd(a.as_ptr().add(j+i));
            let src=load(b);
            let p=_mm256_mul_pd(src,_mm256_set1_pd(rate[0]));
            let q=_mm256_mul_pd(src,_mm256_set1_pd(rate[1]));
            for j in 0..F {
                let o=j*stride;
                let center=load(o+b);
                let h=_mm256_add_pd(load(o+b-1),load(o+b+1));
                let sum=_mm256_add_pd(_mm256_add_pd(h,_mm256_add_pd(load(o+l),load(o+r))),_mm256_add_pd(load(o+u),load(o+v)));
                let mut d=_mm256_mul_pd(_mm256_set1_pd(0.25),_mm256_sub_pd(sum,_mm256_mul_pd(_mm256_set1_pd(6.),center)));
                if F==3 {
                    d=match j {0=>_mm256_sub_pd(_mm256_sub_pd(d,p),q),1=>_mm256_add_pd(d,p),_=>_mm256_add_pd(d,q)};
                }
                let mut val=_mm256_add_pd(center,_mm256_mul_pd(d,_mm256_set1_pd(1./256.)));
                let pos=j*dest_stride+dst+i;
                bad|=invalid(val);
                if AVG {
                    val=_mm256_mul_pd(_mm256_add_pd(val,_mm256_loadu_pd(original.as_ptr().add(pos))),_mm256_set1_pd(0.5));
                    bad|=invalid(val);
                }
                _mm256_storeu_pd(out.as_mut_ptr().add(pos),val);
            }
            if i==x-5 {break}
            i=(i+4).min(x-5);
        }
        for (i,adj) in [(0,1),(x-1,x-2)] {
            let p=a[b+i]*rate[0];
            let q=a[b+i]*rate[1];
            for j in 0..F {
                let o=j*stride;
                let center=a[o+b+i];
                let mut d=0.25*((a[o+b+adj]+a[o+b+adj])+(a[o+l+i]+a[o+r+i])+(a[o+u+i]+a[o+v+i])-6.*center);
                if F==3 {d=match j {0=>d-p-q,1=>d+p,_=>d+q};}
                let mut val=center+d/256.;
                if !(val>=0. && val.is_finite()){return 1}
                let pos=j*dest_stride+dst+i;
                if AVG {val=0.5*(val+original[pos]);}
                if !val.is_finite(){return 1}
                out[pos]=val;
            }
        }
    }
    bad
}
#[target_feature(enable="avx2")]
unsafe fn invalid(v:__m256d)->i32 {
    _mm256_movemask_pd(_mm256_or_pd(
        _mm256_cmp_pd::<_CMP_NGE_UQ>(v,_mm256_setzero_pd()),
        _mm256_cmp_pd::<_CMP_GT_OQ>(v,_mm256_set1_pd(f64::MAX))))
}

use std::sync::mpsc::{sync_channel,SyncSender,Receiver};
use std::thread::{self,JoinHandle};

#[cfg(target_os="linux")]
fn affinity(set:usize)->usize {
    extern "C" {
        fn sched_getaffinity(pid:i32,len:usize,mask:*mut usize)->i32;
        fn sched_setaffinity(pid:i32,len:usize,mask:*const usize)->i32;
    }
    let mut bits=[0usize;16];
    unsafe {
        if set!=0 {
            bits[0]=set;
            assert_eq!(sched_setaffinity(0,128,bits.as_ptr()),0);
        }
        assert_eq!(sched_getaffinity(0,128,bits.as_mut_ptr()),0);
    }
    if set!=0 {assert_eq!(bits[0],set);}
    bits[0]
}

#[cfg(windows)]
fn affinity(set:usize)->usize {
    #[link(name="kernel32")]
    extern "system" {
        fn GetCurrentProcess()->isize;
        fn GetCurrentThread()->isize;
        fn GetProcessAffinityMask(p:isize,a:*mut usize,b:*mut usize)->i32;
        fn SetThreadAffinityMask(t:isize,a:usize)->usize;
    }
    unsafe{
        if set!=0 {
            assert_ne!(SetThreadAffinityMask(GetCurrentThread(),set),0);
            return set;
        }
        let (mut a,mut b)=(0,0);
        assert_ne!(GetProcessAffinityMask(GetCurrentProcess(),&mut a,&mut b),0);
        a
    }
}
struct Trial {
    start: SyncSender<(usize,usize)>,
    ready: SyncSender<usize>,
    result: Receiver<(i32,usize)>,
    handle: Option<JoinHandle<()>>,
}
impl Trial {
    fn new(plan:Spatial,n:usize,f:usize,mask:usize,kind:usize)->Self {
        let (start,rx)=sync_channel::<(usize,usize)>(1);
        let (ready,queue)=sync_channel::<usize>(528);
        let (tx,result)=sync_channel(1);
        let handle=thread::spawn(move||{
            affinity(mask);
            let mut replay=Replay::new(&plan);
            while let Ok((parts,address))=rx.recv(){
                if parts==0 {break}
                let base=address as *const f64;
                let mut bad=false;
                let mut count=0;
                let ok=replay.run(&plan,kind,|frame,state|{
                    for part in 0..parts {
                        let unit=frame*parts+part+1;
                        let signal=queue.recv().unwrap();
                        if signal==usize::MAX {return false;}
                        assert_eq!(signal,unit);
                        let lo=n*part/parts;
                        let hi=n*(part+1)/parts;
                        for j in 0..f {
                            // Acquire or queue receive precedes reading this immutable region.
                            let values=unsafe{std::slice::from_raw_parts(base.add((j*33+frame)*n+lo),hi-lo)};
                            for (&v,&x) in values.iter().zip(&state[j*n+lo..j*n+hi]) {
                                bad |= !((v>=0.) & ((v-x).abs()<=1e-10));
                            }
                            count+=hi-lo;
                        }
                    }
                    true
                });
                if ok==Some(false) {break;}
                assert_eq!(ok,Some(true));
                tx.send((if bad {2}else{0},count)).unwrap();
            }
        });
        Self{start,ready,result,handle:Some(handle)}
    }
}
impl Drop for Trial {
    fn drop(&mut self){
        // Cancel a partial iteration before its backing storage is released.
        let _=self.ready.try_send(usize::MAX);
        let _=self.start.send((0,0));
        let _=self.handle.take().unwrap().join();
    }
}

struct Case {
    trials:Vec<Trial>, pin:usize,
    shape:[usize;3], fields:usize, n:usize, initial:Vec<f64>,
    state:Vec<f64>,tmp:Vec<f64>,end:Vec<f64>,history:Vec<f64>,
    wide:bool,
}
impl Case {
    fn run(&mut self,mode:usize,fault:Option<usize>)->[u64;5]{
        let f=self.fields;
        let n=self.n;
        let worker=match mode {2..=7=>mode-2,9=>0,10=>1,11=>5,_=>0};
        let parts=if matches!(mode,0|1|8){0}else{4};
        let trial=&self.trials[worker];
        affinity(self.pin);
        let c=cpu();
        let t=Instant::now();
        let base=self.history.as_mut_ptr();
        if parts>0 {trial.start.send((parts,base as usize)).unwrap();}
        let mut publications=0;
        self.state.copy_from_slice(&self.initial);
        for frame in 0..33 {
            if frame>0 {
                if mode>=8 {
                    let run:unsafe fn(&[f64],&mut[f64],[usize;3],usize)=if self.wide {stage5}else{stage2};
                    unsafe {
                        run(&self.state,&mut self.tmp,self.shape,f);
                        run(&self.tmp,&mut self.end,self.shape,f);
                    }
                }else{
                    stage(&self.state,&mut self.tmp,self.shape,f);
                    stage(&self.tmp,&mut self.end,self.shape,f);
                }
                for (v,&y) in self.state.iter_mut().zip(&self.end){*v=(*v+y)*0.5;}
            }
            let chunks=parts.max(1);
            for part in 0..chunks {
                let lo=n*part/chunks;
                let hi=n*(part+1)/chunks;
                for j in 0..f {
                    let offset=(j*33+frame)*n+lo;
                    unsafe{
                        let dst=base.add(offset);
                        std::ptr::copy_nonoverlapping(self.state.as_ptr().add(j*n+lo),dst,hi-lo);
                        if fault==Some(j*33+frame) && part+1==chunks {
                            let v=dst.add(hi-lo-1);
                            *v=if frame==16 {f64::NAN}else{*v+1e-6};
                        }
                    }
                }
                if parts>0 {
                    trial.ready.send(frame*parts+part+1).unwrap();
                    publications+=1;
                }
            }
        }
        let mid=t.elapsed().as_nanos() as u64;
        let status=if parts>0 {
            let (code,count)=trial.result.recv().unwrap();
            assert_eq!(count,33*n*f);
            code
        }else{0};
        let total=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        assert_eq!(status,if fault.is_some(){2}else{0});
        [total,total-mid,used,status as u64,publications]
    }
}

#[test]
#[ignore]
fn qualify(){
    let all=affinity(0);
    assert!(all.count_ones()>=2 && is_x86_feature_detected!("avx2"));
    let pin=1usize<<all.trailing_zeros();
    let other=1usize<<(63-all.leading_zeros());
    let shard=std::env::var("SHARD").unwrap().parse::<u64>().unwrap();
    let backend=if is_x86_feature_detected!("avx512f") {"avx512"} else if is_x86_feature_detected!("avx2") {"avx2"} else {panic!("SIMD unavailable")};
    let mut output=BufWriter::new(File::create(if std::env::var_os("PROFILE_MODE").is_some(){String::from("profile.tmp")}else{format!("part-{shard}.jsonl")}).unwrap());
    for shape in [[5usize,5,17],[8,8,65],[32,32,32],[32,55,111]] {
        for f in [1usize,3] {
            let profile=std::env::var("PROFILE_MODE").ok();
            if profile.is_some() && (shape[0]!=32 || shape[1]!=55 || f!=3) {continue;}
            let n=shape.iter().product::<usize>();
            let initial:Vec<f64>=(0..n*f).map(|j|0.25+((j*7919+123)%4096) as f64/4096.).collect();
            let species:Vec<_>=(0..f).map(|j|json!({"domain":"v","name":(["a","b","c"][j]),"diffusion":0.25,"initial":&initial[j*n..j*n+n]})).collect();
            let mut model=json!({"version":1,"shape":shape,"spacing":[1,1,1],"endpoint":true,
                "labels":vec![1;n],"volumes":{"v":1},"interfaces":{},"species":species,
                "parameters":{"p":0.5,"q":0.25},"times":(0..33).map(|x|x as f64/256.).collect::<Vec<_>>(),
                "max_step":0.005,"reactions":[]});
            if f==3 {model["reactions"]=json!([
                {"domain":"v","formula":"p*a","changes":{"a":-1,"b":1},"reversible":false},
                {"domain":"v","formula":"a*q","changes":{"a":-1,"c":1},"reversible":false}]);}
            let trials=(2..=7).map(|kind|{
                model["backend"]=json!(if kind==3 {backend}else{"avx2"});
                let plan=Spatial::build(serde_json::from_value(model.clone()).unwrap()).unwrap();
                Trial::new(plan,n,f,other,kind)
            }).collect();
            drop(model);
            let mut case=Case{shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
                history:vec![0.;33*n*f],trials,pin,wide:backend=="avx512"};
            if let Some(key)=profile {
                let mode=key.parse::<usize>().unwrap();
                for _ in 0..30 {case.run(mode,None);}
                continue;
            }
            case.run(0,None);
            let reference=case.history.clone();
            let bytes=unsafe{std::slice::from_raw_parts(reference.as_ptr().cast::<u8>(),reference.len()*8)};
            let digest=format!("{:x}",Sha256::digest(bytes));
            let mut seed=30001+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            for mode in (2..=7).chain(9..=11) {
                for j in 0..f {for frame in [0,16,32]{case.run(mode,Some(j*33+frame));}}
            }
            for mode in 0..12 {
                case.run(mode,None);
                assert!(case.history==reference);
            }
            for cycle in 0..9 {
                let mut modes=[0,1,2,3,4,5,6,7,8,9,10,11];shuffle(&mut modes);
                let mut orders=[0,1,2,3,4,5,6,7,8,9,10,11];shuffle(&mut orders);
                for order in orders {
                    let seq=[0usize,1,11,2,10,3,9,4,8,5,7,6].map(|v|modes[(v+order)%12]);
                    let mut row=[[0u64;5];12];
                    for id in seq {
                        row[id]=case.run(id,None);
                        assert!(case.history==reference);
                    }
                    writeln!(output,"{}",json!([shard,n,f,backend,digest,cycle,seq,row,all])).unwrap();
                }
            }
            output.flush().unwrap();
            println!("VB030 {shard} {n} {f} {backend} {digest}");
        }
    }
}
