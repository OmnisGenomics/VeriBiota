//! Public synthetic workload. No Studio dependency.
use super::{Spatial,worker::*};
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

use std::sync::{Arc,atomic::{AtomicUsize,Ordering::{Acquire,Release,Relaxed}},mpsc::{sync_channel,SyncSender,Receiver}};
use std::thread::{self,JoinHandle};

#[repr(align(64))]
struct Counter(AtomicUsize);
struct Trial {
    start: SyncSender<(usize,usize)>,
    ready: SyncSender<usize>,
    result: Receiver<(i32,usize)>,
    frontier: Arc<Counter>,
    checked: Arc<Counter>,
    handle: Option<JoinHandle<()>>,
}
impl Trial {
    fn new(plan:Spatial,n:usize,f:usize)->Self {
        let (start,rx)=sync_channel::<(usize,usize)>(1);
        let (ready,queue)=sync_channel::<usize>(132);
        let (tx,result)=sync_channel(1);
        let frontier=Arc::new(Counter(AtomicUsize::new(0)));
        let checked=Arc::new(Counter(AtomicUsize::new(0)));
        let high=frontier.clone();
        let done=checked.clone();
        let handle=thread::spawn(move||{
            while let Ok((mode,address))=rx.recv(){
                if mode==0 {break}
                let base=address as *const f64;
                let parts=if mode==7 {4}else{1};
                let mut seen=0;
                let mut bad=false;
                let mut count=0;
                let ok=plan.drive(|frame,state|{
                    for part in 0..parts {
                        let unit=frame*parts+part+1;
                        if mode==6 {
                            let mut spins=0;
                            while high.0.load(Acquire)<unit {
                                if spins<128 {std::hint::spin_loop();spins+=1}
                                else {thread::yield_now()}
                            }
                        } else if unit>seen {
                            seen=queue.recv().unwrap();
                            assert!((unit..=33*parts).contains(&seen));
                        }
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
                    if mode==4 {done.0.store(frame+1,Release);}
                    true
                });
                assert_eq!(ok,Some(true));
                tx.send((if bad {2}else{0},count)).unwrap();
            }
        });
        Self{start,ready,result,frontier,checked,handle:Some(handle)}
    }
}
impl Drop for Trial {
    fn drop(&mut self){
        // Cancel a partial iteration before its backing storage is released.
        self.frontier.0.store(usize::MAX,Release);
        let _=self.ready.try_send(usize::MAX);
        let _=self.start.send((0,0));
        let _=self.handle.take().unwrap().join();
    }
}

struct Case {
    trial:Trial,
    shape:[usize;3], fields:usize, n:usize, initial:Vec<f64>,
    state:Vec<f64>,tmp:Vec<f64>,end:Vec<f64>,history:Vec<f64>,
    workers:[*mut Worker;2],
}
impl Drop for Case {
    fn drop(&mut self){unsafe{
        for w in self.workers {veribiota_worker_free(w);}
    }}
}
impl Case {
    fn run(&mut self,mode:usize,fault:Option<usize>)->[u64;5]{
        let f=self.fields;
        let n=self.n;
        let lengths=[33*n;3];
        let mut bases=[std::ptr::null();3];
        let base=self.history.as_mut_ptr();
        for j in 0..f {bases[j]=unsafe{base.add(j*33*n)};}
        let c=cpu();
        let t=Instant::now();
        let w=self.workers[usize::from(mode==3)];
        let default=if n<=1024 {12}else if n<=8192 {8}else{4};
        let mut batch=default;
        if mode==2 || mode==3 {
            batch=unsafe{veribiota_worker_begin(w,bases.as_ptr(),lengths.as_ptr(),f)};
            assert_eq!(batch,if mode==2 {default}else{1});
        } else if mode>=4 {
            self.trial.checked.0.store(0,Relaxed);
            self.trial.frontier.0.store(0,Relaxed);
            self.trial.start.send((mode,base as usize)).unwrap();
            if mode==4 {batch=1;}
        }
        let mut last=0;
        let mut publications=0;
        self.state.copy_from_slice(&self.initial);
        for frame in 0..33 {
            if frame>0 {
                stage(&self.state,&mut self.tmp,self.shape,f);
                stage(&self.tmp,&mut self.end,self.shape,f);
                for (v,&y) in self.state.iter_mut().zip(&self.end){*v=(*v+y)*0.5;}
            }
            let parts=if mode==7 {4}else{1};
            for part in 0..parts {
                let lo=n*part/parts;
                let hi=n*(part+1)/parts;
                for j in 0..f {
                    let offset=(j*33+frame)*n+lo;
                    unsafe{
                        let dst=base.add(offset);
                        std::ptr::copy_nonoverlapping(self.state.as_ptr().add(j*n+lo),dst,hi-lo);
                        if fault==Some(j*33+frame) && part+1==parts {
                            let v=dst.add(hi-lo-1);
                            *v=if frame==16 {f64::NAN}else{*v+1e-6};
                        }
                    }
                }
                if mode==7 {
                    self.trial.ready.send(frame*parts+part+1).unwrap();
                    publications+=1;
                }
            }
            let end=frame+1;
            if (2..=6).contains(&mode) && (end-last>=batch || end==33) {
                match mode {
                    2|3=>assert_eq!(unsafe{veribiota_worker_publish(w,end)},0),
                    6=>self.trial.frontier.0.store(end,Release),
                    _=>self.trial.ready.send(end).unwrap(),
                }
                publications+=1;
                last=end;
                let remain=33-end;
                if mode==4 {
                    let lag=end.saturating_sub(self.trial.checked.0.load(Acquire));
                    batch=lag.clamp(1,default).min((remain/3).max(1));
                } else if mode==5 {
                    batch=default.min((remain/3).max(1));
                }
            }
        }
        let mid=t.elapsed().as_nanos() as u64;
        let status=match mode {
            2|3=>unsafe{veribiota_worker_finish(w)},
            4..=7=>{
                let (code,count)=self.trial.result.recv().unwrap();
                assert_eq!(count,33*n*f);
                code
            }
            _=>0,
        };
        let total=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        assert_eq!(status,if fault.is_some(){2}else{0});
        [total,total-mid,used,status as u64,publications]
    }
}

#[test]
#[ignore]
fn qualify(){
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
            model["backend"]=json!(backend);
            let data=serde_json::to_vec(&model).unwrap();
            let workers=[0,1].map(|batch|unsafe{veribiota_worker_new(data.as_ptr(),data.len(),batch)});
            assert!(workers.iter().all(|w|!w.is_null()));
            let trial=Trial::new(Spatial::build(serde_json::from_slice(&data).unwrap()).unwrap(),n,f);
            drop(model);
            let mut case=Case{shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
                history:vec![0.;33*n*f],workers,trial};
            case.run(0,None);
            let reference=case.history.clone();
            let bytes=unsafe{std::slice::from_raw_parts(reference.as_ptr().cast::<u8>(),reference.len()*8)};
            let digest=format!("{:x}",Sha256::digest(bytes));
            for mode in 2..8 {
                for j in 0..f {for frame in [0,16,32]{case.run(mode,Some(j*33+frame));}}
            }
            for mode in 0..8 {case.run(mode,None);assert!(case.history==reference);}
            let mut seed=28001+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            for cycle in 0..13 {
                let mut modes=[0,1,2,3,4,5,6,7];shuffle(&mut modes);
                let mut orders=[0,1,2,3,4,5,6,7];shuffle(&mut orders);
                for order in orders {
                    let seq=[0usize,1,7,2,6,3,5,4].map(|v|modes[(v+order)%8]);
                    let mut row=[[0u64;5];8];
                    for id in seq {
                        row[id]=case.run(id,None);
                        assert!(case.history==reference);
                    }
                    writeln!(output,"{}",json!([shard,n,f,backend,digest,cycle,seq,row])).unwrap();
                }
            }
            output.flush().unwrap();
            println!("VB028 {shard} {n} {f} {backend} {digest}");
        }
    }
}
