//! Public synthetic workload. No Studio dependency.
use super::{Spatial,edge32::{ordered_power_v1,EdgeReplay}};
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
fn stage(a:&[f64],out:&mut[f64],[z,y,x]:[usize;3],fields:usize,id:usize,kappa:&[f64]){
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
    // Independent producer equations. The verifier receives only serialized models.
    for i in 0..n {
        let av=a[i];
        let p=0.5;
        let q=0.25;
        match id {
            0=>out[i]-=p*ordered_power_v1(av,2).unwrap()/(q+av),
            8=>out[i]-=p*(av*av)/(q+av),
            1=>{let v=p*(av-a[n+i]);out[i]-=v;out[n+i]+=v;}
            2=>{let v=kappa[i]*av;out[i]-=v;out[n+i]+=v;}
            3=>{let v=p*av*a[n+i];out[i]-=v;out[n+i]-=v;out[2*n+i]+=v;}
            4=>{
                let v=kappa[i]*av/(q+a[n+i]);
                out[i]-=v;out[n+i]+=v;
                let w=q*a[n+i];out[n+i]-=w;out[2*n+i]+=w;
            }
            5=>{
                let v=p*(av*a[n+i]-a[2*n+i]*q);
                out[i]-=v;out[n+i]-=v;out[2*n+i]+=v;
                let w=q*a[2*n+i];out[2*n+i]-=w;out[3*n+i]+=w;
            }
            6=>{let v=p*av;let w=av*q;out[i]-=v;out[n+i]+=v;out[i]-=w;out[2*n+i]+=w;}
            7=>{let v=ordered_power_v1(av,3).unwrap();out[i]-=p*v/(q+v);}
            9=>{let v=av*av*av;out[i]-=p*v/(q+v);}
            10..=13=>{
                let factor=if id<12 {p}else{kappa[i]};
                let v=factor*av;out[i]-=v;out[n+i]+=v;
            }
            14..=17=>{
                let b=a[n+i];
                let (source,coef,denom)=match id {
                    14=>(av,p,q+b),
                    15=>(b,q,p+av),
                    16=>(av,kappa[i],p+b),
                    _=>(b,kappa[i],q+av),
                };
                let v=coef*if id%2==0 {ordered_power_v1(source,2).unwrap()}else{ordered_power_v1(source,3).unwrap()}/denom;
                out[i]-=v;out[n+i]+=v;
            }
            18..=21=>{
                let b=a[n+i];
                let v=match id {
                    18=>q*ordered_power_v1(av,4).unwrap()/(p+b),
                    19=>kappa[i]*ordered_power_v1(p*av,5).unwrap()/(q+av),
                    20=>p*ordered_power_v1(q*(av+b),9).unwrap(),
                    _=>{let x=ordered_power_v1(p*av,17).unwrap();x/(q+x)}
                };
                out[i]-=v;out[n+i]+=v;
            }
            _=>unreachable!()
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
    fn new(plan:Spatial,n:usize,f:usize,mask:usize,kind:usize)->Self {
        let (start,rx)=sync_channel::<(usize,usize)>(1);
        let (ready,queue)=sync_channel::<usize>(528);
        let (tx,result)=sync_channel(1);
        let handle=thread::spawn(move||{
            affinity(mask);
            let mut replay=EdgeReplay::compiled(plan);
            if kind==10 {replay.enable_ordered_v1().unwrap();}
            assert!(replay.uses_compiler());
            assert!(replay.accelerated());
            while let Ok((parts,address))=rx.recv(){
                if parts==0 {break}
                let base=address as *const f64;
                let mut bad=false;
                let mut count=0;
                let visit=|frame:usize,state:&[f64]|{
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
                };
                let ok=replay.drive(visit);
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
    id:usize,kappa:Vec<f64>,
}
impl Case {
    fn run(&mut self,mode:usize,fault:Option<(usize,usize)>)->[u64;5]{
        let f=self.fields;
        let n=self.n;
        let worker=usize::from(mode==10);
        let parts=match mode {0|1=>0,11=>2,_=>4};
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
                stage(&self.state,&mut self.tmp,self.shape,f,self.id,&self.kappa);
                stage(&self.tmp,&mut self.end,self.shape,f,self.id,&self.kappa);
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
                        if let Some((id,site))=fault {
                            if id!=j*33+frame || site<lo || site>=hi {continue;}
                            let v=dst.add(site-lo);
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
    let shapes=[
        ([12usize,13,17],1usize),([16,17,20],2),([17,23,29],2),([23,31,32],3),
        ([25,34,39],3),([30,32,36],4),([32,32,32],3),([32,41,48],1),
        ([12,13,17],1),([32,41,48],1),
        ([16,24,35],2),([16,24,36],2),([16,24,35],2),([16,24,36],2),
        ([18,21,28],2),([21,24,33],2),([22,25,36],2),([26,28,41],2),
        ([18,25,31],2),([21,29,36],2),([25,27,37],2),([30,31,40],2)
    ];
    for slot in 0..shapes.len() {
        let id=(slot+shard as usize)%shapes.len();
        let (shape,f)=shapes[id];
        let init_id=match id {8=>0,9=>7,12|13=>id-2,_=>id};
        {
            let n=shape.iter().product::<usize>();
            let initial:Vec<f64>=(0..n*f).map(|j|0.25+((j*7919+123+if id==6 {0}else{(init_id+1)*41})%4096) as f64/4096.).collect();
            let species:Vec<_>=(0..f).map(|j|json!({"domain":"v","name":(["a","b","c","d"][j]),"diffusion":0.25,"initial":&initial[j*n..j*n+n]})).collect();
            let mut model=json!({"version":1,"shape":shape,"spacing":[1,1,1],"endpoint":true,
                "labels":vec![1;n],"volumes":{"v":1},"interfaces":{},"species":species,
                "parameters":{"p":0.5,"q":0.25},"times":(0..33).map(|x|x as f64/256.).collect::<Vec<_>>(),
                "max_step":0.005,"reactions":[]});
            let kappa:Vec<f64>=(0..n).map(|i|0.125+((i*73+17)%512) as f64/2048.).collect();
            if matches!(id,2|4|12|13|16|17|19) {model["parameters"]["k"]=json!(&kappa);}
            let law=|formula:&str,changes:serde_json::Value,reversible:bool|
                json!({"domain":"v","formula":formula,"changes":changes,"reversible":reversible});
            let ab=json!({"a":-1,"b":1});
            let abc=json!({"a":-1,"b":-1,"c":1});
            let bc=json!({"b":-1,"c":1});
            let laws=match id {
                0=>vec![law("p*a^2/(q+a)",json!({"a":-1}),false)],
                1=>vec![law("p*(a-b)",ab,true)],
                2=>vec![law("k*a",ab,false)],
                3=>vec![law("p*a*b",abc,false)],
                4=>vec![law("k*a/(q+b)",ab,false),law("q*b",bc,false)],
                5=>vec![law("p*(a*b-c*q)",abc,true),law("q*c",json!({"c":-1,"d":1}),false)],
                6=>vec![law("p*a",ab,false),law("a*q",json!({"a":-1,"c":1}),false)],
                7=>vec![law("p*a^3/(q+a^3)",json!({"a":-1}),false)],
                8=>vec![law("p*(a*a)/(q+a)",json!({"a":-1}),false)],
                9=>vec![law("p*(a*a*a)/(q+a*a*a)",json!({"a":-1}),false)],
                10|11=>vec![law("p*a",ab,false)],
                12|13=>vec![law("k*a",ab,false)],
                14..=17=>{
                    let source=if id%2==0 {"a"}else{"b"};
                    let other=if id%2==0 {"b"}else{"a"};
                    let power=2+id%2;
                    let coef=["p","q","k","k"][id-14];
                    let base=["q","p","p","q"][id-14];
                    let expr=format!("{coef}*{source}^{power}/({base}+{other})");
                    vec![law(&expr,ab,false)]
                }
                18=>vec![law("q*a^4/(p+b)",ab,false)],
                19=>vec![law("k*(p*a)^5/(q+a)",ab,false)],
                20=>vec![law("p*(q*(a+b))^9",ab,false)],
                21=>vec![law("(p*a)^17/(q+(p*a)^17)",ab,false)],
                _=>unreachable!()
            };
            model["reactions"]=json!(laws);
            model["backend"]=json!("avx2");
            let data=serde_json::to_vec(&model).unwrap();
            let mut independent=EdgeReplay::from_json_ordered_v1(&data).unwrap();
            assert!(independent.uses_compiler());
            let trials=[2,10].iter().map(|&kind|{
                let plan=Spatial::build(serde_json::from_slice(&data).unwrap()).unwrap();
                Trial::new(plan,n,f,other,kind)
            }).collect();
            drop(model);
            let mut case=Case{shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
                history:vec![0.;33*n*f],trials,pin,id,kappa};
            case.run(0,None);
            let reference=case.history.clone();
            assert_eq!(independent.verify(&reference.chunks_exact(33*n).collect::<Vec<_>>()),Some(true));
            // Hash actual replay in frame order. Record exact differences
            // separately from the public absolute-tolerance verdict.
            let mut sha=Sha256::new();
            let mut differences=0usize;
            assert_eq!(independent.drive(|frame,state|{
                for (field,values) in state.chunks_exact(n).enumerate(){
                    let at=(field*33+frame)*n;
                    for (x,y) in values.iter().zip(&reference[at..at+n]){
                        differences+=usize::from(x.to_bits()!=y.to_bits());
                        sha.update(x.to_le_bytes());
                    }
                }
                true
            }),Some(true));
            let replay_hash=format!("{:x}",sha.finalize());
            drop(independent);
            let bytes=unsafe{std::slice::from_raw_parts(reference.as_ptr().cast::<u8>(),reference.len()*8)};
            let digest=format!("{:x}",Sha256::digest(bytes));
            let mut seed=34001+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            for mode in [2usize,10] {
                for j in 0..f {
                    for (frame,site) in [(0,0),(0,n-1),(16,n-1),(16,n/2),(32,shape[2]-1),(32,n-1)] {
                        case.run(mode,Some((j*33+frame,site)));
                    }
                }
            }
            for mode in [0usize,1,2,10] {
                case.run(mode,None);
                assert!(case.history==reference);
            }
            for cycle in 0..27 {
                let mut modes=[0,1,2,10];shuffle(&mut modes);
                let mut orders=[0,1,2,3];shuffle(&mut orders);
                for order in orders {
                    let seq=[0usize,1,3,2].map(|v|modes[(v+order)%4]);
                    let mut row=[[0u64;5];12];
                    for id in seq {
                        row[id]=case.run(id,None);
                        assert!(case.history==reference);
                    }
                    writeln!(output,"{}",json!([shard,shape,f,backend,digest,cycle,seq,[row[0],row[1],row[2],row[10]],all,id,replay_hash,differences])).unwrap();
                }
            }
            output.flush().unwrap();
            println!("VB034 {shard} {n} {f} {backend} {digest}");
        }
    }
}
