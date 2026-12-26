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
    fn new(plan:Spatial,n:usize,f:usize,mask:usize)->Self {
        let (start,rx)=sync_channel::<(usize,usize)>(1);
        let (ready,queue)=sync_channel::<usize>(528);
        let (tx,result)=sync_channel(1);
        let handle=thread::spawn(move||{
            affinity(mask);
            while let Ok((parts,address))=rx.recv(){
                if parts==0 {break}
                let base=address as *const f64;
                let mut bad=false;
                let mut count=0;
                let ok=plan.drive(|frame,state|{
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
    trials:[Trial;3], all:usize, pin:usize, choice:(usize,usize),
    shape:[usize;3], fields:usize, n:usize, initial:Vec<f64>,
    state:Vec<f64>,tmp:Vec<f64>,end:Vec<f64>,history:Vec<f64>,
    fresh:Vec<f64>,
}
impl Case {
    fn run(&mut self,mode:usize,fault:Option<usize>)->[u64;5]{
        let f=self.fields;
        let n=self.n;
        let (worker,parts)=match mode {
            2..=6 => (0,1usize<<(mode-2)),
            7 => (1,4),
            8 => (2,4),
            9 => (0,4),
            10 => self.choice,
            _ => (0,0),
        };
        let trial=&self.trials[worker];
        affinity(if mode==7 || mode==11 {self.all}else{self.pin});
        let c=cpu();
        let t=Instant::now();
        if mode==9 {self.fresh=vec![0.;33*n*f];}
        let base=if mode==9 {self.fresh.as_mut_ptr()}else{self.history.as_mut_ptr()};
        if parts>0 {trial.start.send((parts,base as usize)).unwrap();}
        let mut publications=0;
        self.state.copy_from_slice(&self.initial);
        for frame in 0..33 {
            if frame>0 {
                stage(&self.state,&mut self.tmp,self.shape,f);
                stage(&self.tmp,&mut self.end,self.shape,f);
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
    let mut output=BufWriter::new(File::create(format!("part-{shard}.jsonl")).unwrap());
    for shape in [[5usize,5,17],[8,8,65],[32,32,32],[32,55,111]] {
        for f in [1usize,3] {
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
            let mut make=|isa:&str,mask:usize|{
                model["backend"]=json!(isa);
                Trial::new(Spatial::build(serde_json::from_value(model.clone()).unwrap()).unwrap(),n,f,mask)
            };
            let trials=[make(backend,other),make(backend,all),make("avx2",other)];
            drop(model);
            let mut case=Case{shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
                history:vec![0.;33*n*f],fresh:Vec::new(),trials,all,pin,choice:(0,4)};
            case.run(0,None);
            let reference=case.history.clone();
            let bytes=unsafe{std::slice::from_raw_parts(reference.as_ptr().cast::<u8>(),reference.len()*8)};
            let digest=format!("{:x}",Sha256::digest(bytes));
            let mut seed=29001+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            // Separate calibration, frozen per job and scene before all scored trials.
            let mut scores=Vec::new();
            for worker in [0,2] {
                if worker==2 && backend=="avx2" {continue;}
                for parts in [1,2,4,8,16] {
                    case.choice=(worker,parts);
                    let mut times=[0u64;5];
                    case.run(10,None);
                    for value in &mut times {
                        *value=case.run(10,None)[0];
                        assert!(case.history==reference);
                    }
                    times.sort_unstable();
                    scores.push((times[2],worker,parts));
                }
            }
            let (_,worker,parts)=*scores.iter().min().unwrap();
            case.choice=(worker,parts);
            for mode in 2..=10 {
                for j in 0..f {for frame in [0,16,32]{case.run(mode,Some(j*33+frame));}}
            }
            for mode in 0..12 {
                case.run(mode,None);
                if mode==9 {assert!(case.fresh==reference);case.fresh=Vec::new();}
                else {assert!(case.history==reference);}
            }
            for cycle in 0..9 {
                let mut modes=[0,1,2,3,4,5,6,7,8,9,10,11];shuffle(&mut modes);
                let mut orders=[0,1,2,3,4,5,6,7,8,9,10,11];shuffle(&mut orders);
                for order in orders {
                    let seq=[0usize,1,11,2,10,3,9,4,8,5,7,6].map(|v|modes[(v+order)%12]);
                    let mut row=[[0u64;5];12];
                    for id in seq {
                        row[id]=case.run(id,None);
                        if id==9 {assert!(case.fresh==reference);case.fresh=Vec::new();}
                        else {assert!(case.history==reference);}
                    }
                    writeln!(output,"{}",json!([shard,n,f,backend,digest,cycle,seq,row,all,worker,parts,scores])).unwrap();
                }
            }
            output.flush().unwrap();
            println!("VB029 {shard} {n} {f} {backend} {digest}");
        }
    }
}
