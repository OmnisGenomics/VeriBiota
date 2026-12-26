//! VERIBIOTA-038. Frozen synthetic fixtures, benchmark-only protocols.
//! 2 Edge35, 10 Edge37, 11 batched, 12 adaptive, 13 fixed signals,
//! 14 combines 11-13. Modes 20-24 never dispatch a worker.
const MAIN:[usize;8]=[0,1,2,10,11,12,13,14];
const PROBES:[usize;6]=[0,20,21,22,23,24];

fn should_publish(mode:usize,frame:usize,part:usize,parts:usize)->bool {
    if mode==20 {return false;}
    if matches!(mode,11|14|23) && frame<30 {
        return frame%2==1 && part+1==parts;
    }
    true
}

#[test]
fn publication_schedule() {
    for parts in [1,2,4] {
        for mode in [2,10,11,12,13,14,20,21,22,23,24] {
            let mut events=Vec::new();
            for frame in 0..33 {
                for part in 0..parts {
                    if should_publish(mode,frame,part,parts) {
                        events.push(frame*parts+part+1);
                    }
                }
            }
            if mode==20 {assert!(events.is_empty());continue;}
            assert_eq!(events.len(),if matches!(mode,11|14|23){15+3*parts}else{33*parts});
            for k in 1..=8 {assert!(events.contains(&(4*k*parts)));}
            assert_eq!(events.last(),Some(&(33*parts)));
        }
    }
}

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
            22=>out[i]-=kappa[i]*av/(p+av*av),
            23=>out[i]-=q*ordered_power_v1(p*av,8).unwrap()/(q+av),
            24|25=>{
                let v=if id==24 {kappa[i]*ordered_power_v1(av*q,3).unwrap()/(p+av)}
                    else {q*(av-a[n+i])/(p+av)};
                out[i]-=v;out[n+i]+=v;
            }
            26|27=>{
                let b=a[n+i];
                let v=if id==26 {q*ordered_power_v1(b*q,3).unwrap()/(p+b*q)}
                    else {q*ordered_power_v1(q*(av+b),4).unwrap()/(p+a[2*n+i])};
                out[i]-=v;out[n+i]-=v;out[2*n+i]+=v;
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
use std::sync::{Arc, atomic::{AtomicUsize,Ordering}};

// The next history cannot start until the prior result has been received.
// A single writer releases consecutive immutable ranges per history.
#[repr(align(128))]
struct Published(AtomicUsize);
impl Published {
    fn wait(&self,unit:usize)->bool {
        let mut spins=0;
        loop {
            let seen=self.0.load(Ordering::Acquire);
            if seen>=unit {return seen!=usize::MAX;}
            if spins==8192 {thread::yield_now();spins=0;}
            std::hint::spin_loop();
            spins+=1;
        }
    }
}

fn chunks(values:usize)->usize {
    if values<=32768 {1} else if values<=65536 {2} else {4}
}

#[target_feature(enable="avx2")]
unsafe fn mismatch(x:&[f64],y:&[f64])->bool{
    use std::arch::x86_64::*;
    assert_eq!(x.len(),y.len());
    let mut bad=_mm256_setzero_pd();
    let mut i=0;
    while i+4<=x.len() {
        let v=_mm256_loadu_pd(x.as_ptr().add(i));
        let expected=_mm256_loadu_pd(y.as_ptr().add(i));
        let delta=_mm256_andnot_pd(_mm256_set1_pd(-0.),_mm256_sub_pd(v,expected));
        let ok=_mm256_and_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(v,_mm256_setzero_pd()),
            _mm256_cmp_pd::<_CMP_LE_OQ>(delta,_mm256_set1_pd(1e-10)));
        bad=_mm256_or_pd(bad,_mm256_xor_pd(ok,_mm256_castsi256_pd(_mm256_set1_epi64x(-1))));
        i+=4;
    }
    let mut failed=_mm256_movemask_pd(bad)!=0;
    while i<x.len(){
        failed|=!((x[i]>=0.) & ((x[i]-y[i]).abs()<=1e-10));
        i+=1;
    }
    failed
}

#[test]
fn range_checks(){
    if !is_x86_feature_detected!("avx2"){return;}
    for n in 1..=33 {
        let expected=vec![0.;n];
        for i in 0..n {
            for (v,bad) in [(1e-10,false),(-0.,false),(-1e-15,true),(1.01e-10,true),
                (f64::INFINITY,true),(f64::NAN,true)] {
                let mut values=expected.clone();
                values[i]=v;
                assert_eq!(unsafe {mismatch(&values,&expected)},bad);
            }
        }
    }
    let mark=Published(AtomicUsize::new(2));
    assert!(mark.wait(1));
    mark.0.store(usize::MAX,Ordering::Release);
    assert!(!mark.wait(3));
}



// Use guest topology only. A VM cannot promise exclusive host cores.
#[cfg(target_os="linux")]
fn core_mask(all:usize)->usize {
    let key=|n:usize|{
        let read=|field:&str|std::fs::read_to_string(format!("/sys/devices/system/cpu/cpu{n}/topology/{field}")).unwrap().trim().parse::<i32>().unwrap();
        (read("physical_package_id"),read("core_id"))
    };
    let first=key(all.trailing_zeros() as usize);
    (0..64).filter(|&n|all&(1usize<<n)!=0 && key(n)==first).fold(0,|m,n|m|(1usize<<n))
}
#[cfg(windows)]
fn core_mask(all:usize)->usize {
    // SYSTEM_LOGICAL_PROCESSOR_INFORMATION on Windows x64.
    #[repr(C)]
    #[derive(Copy,Clone)]
    struct Entry { mask:usize, relation:u32, pad:u32, data:[u64;2] }
    #[link(name="kernel32")]
    extern "system" {fn GetLogicalProcessorInformation(buf:*mut Entry,len:*mut u32)->i32;}
    let mut len=0;
    unsafe{GetLogicalProcessorInformation(std::ptr::null_mut(),&mut len);}
    let mut entries=vec![Entry{mask:0,relation:0,pad:0,data:[0;2]};len as usize/32];
    assert_eq!(len as usize,std::mem::size_of_val(&entries[..]));
    assert_ne!(unsafe{GetLogicalProcessorInformation(entries.as_mut_ptr(),&mut len)},0);
    let first=1usize<<all.trailing_zeros();
    entries.iter().find(|e|e.relation==0 && e.mask&first!=0).unwrap().mask & all
}

#[repr(align(128))]
struct Gate(AtomicUsize);
impl Gate {
    // Sequential consistency for the two-variable missed-wakeup protocol.
    // Recheck after arming. A notification before park leaves a wake token.
    fn await_range(&self,mark:&Published,unit:usize)->bool {
        loop {
            let seen=mark.0.load(Ordering::Acquire);
            if seen>=unit {return seen!=usize::MAX;}
            self.0.store(unit,Ordering::SeqCst);
            if mark.0.load(Ordering::SeqCst)<unit {thread::park();}
            self.0.store(0,Ordering::SeqCst);
        }
    }
    fn publish(&self,mark:&Published,unit:usize,handle:&thread::Thread) {
        mark.0.store(unit,Ordering::SeqCst);
        let need=self.0.load(Ordering::SeqCst);
        if need!=0 && unit>=need {handle.unpark();}
    }
}

#[test]
fn parked_delivery_and_cancel(){
    let pair=Arc::new((Gate(AtomicUsize::new(0)),Published(AtomicUsize::new(0))));
    let worker=pair.clone();
    let join=thread::spawn(move||{
        for i in 1..=4096 {assert!(worker.0.await_range(&worker.1,i));}
        assert!(!worker.0.await_range(&worker.1,4097));
    });
    for i in 1..=4096 {
        pair.0.publish(&pair.1,i,join.thread());
        if i%3==0 {thread::yield_now();}
    }
    while pair.0.0.load(Ordering::Acquire)!=4097 {thread::yield_now();}
    pair.0.publish(&pair.1,usize::MAX,join.thread());
    join.join().unwrap();
}
// Producer-only running time (Linux ns) or scheduled cycles (Windows).
// Sample outside the timed interval so the probes never count as replay.
#[cfg(target_os="linux")]
fn producer_counter()->u64 {
    extern "C" { fn clock_gettime(id:i32,t:*mut i64)->i32; }
    let mut t=[0i64;2];
    assert_eq!(unsafe {clock_gettime(3,t.as_mut_ptr())},0);
    (t[0]*1_000_000_000+t[1]) as u64
}
#[cfg(windows)]
fn producer_counter()->u64 {
    #[link(name="kernel32")]
    extern "system" {
        fn GetCurrentThread()->isize;
        fn QueryThreadCycleTime(h:isize,cycles:*mut u64)->i32;
    }
    let mut x=0;
    assert_ne!(unsafe {QueryThreadCycleTime(GetCurrentThread(),&mut x)},0);
    x
}
#[cfg(not(any(windows,target_os="linux")))]
fn producer_counter()->u64 {panic!("unsupported")}

struct Trial {
    epoch:Instant,
    progress:Arc<Published>,
    gate:Arc<Gate>,
    saving:bool,
    start:SyncSender<usize>,
    result:Receiver<(i32,u64,usize)>,
    handle:Option<JoinHandle<()>>,
}
impl Trial {
    fn new(plan:Spatial,n:usize,f:usize,mask:usize,kind:usize)->Self {
        let (start,rx)=sync_channel::<usize>(1);
        let (tx,result)=sync_channel(1);
        let progress=Arc::new(Published(AtomicUsize::new(0)));
        let mark=progress.clone();
        let gate=Arc::new(Gate(AtomicUsize::new(0)));
        let wait=gate.clone();
        let saving=kind!=2;
        let isolated=matches!(kind,13|14);
        let adaptive=matches!(kind,12|14);
        let epoch=Instant::now();
        let handle=thread::spawn(move||{
            affinity(mask);
            let mut replay=EdgeReplay::compiled(plan);
            replay.enable_ordered_v1().unwrap();
            replay.share_terms();
            assert!(replay.uses_compiler());
            let parts=chunks(n*f);
            let mut ring=if saving {vec![0.;4*n*f]}else{Vec::new()};
            loop {
                let address=rx.recv().unwrap();
                if address==usize::MAX {break;}
                let stamp=epoch.elapsed().as_nanos() as u64;
                let base=address as *const f64;
                let mut bad=false;
                let mut count=0;
                let mut oldest=0;
                let mut sleeps=0;
                let mut compare=|frame:usize,state:&[f64],part:usize,total:usize|{
                    let lo=n*part/total;
                    let hi=n*(part+1)/total;
                    for j in 0..f {
                        // The publication acquire precedes this read. The producer
                        // keeps all ranges immutable until the result is received.
                        let values=unsafe {std::slice::from_raw_parts(base.add((j*33+frame)*n+lo),hi-lo)};
                        bad |= unsafe {mismatch(values,&state[j*n+lo..j*n+hi])};
                        count+=hi-lo;
                    }
                };
                // The fixed-signal producer never reads worker state. It releases
                // the frontier and sends a token after every fourth frame.
                // The worker checks the frontier after every wake. Coalesced
                // or early tokens are safe. No parking after frame 31.
                let receive=|unit:usize,tail:bool|{
                    if isolated && tail {return mark.wait(unit);}
                    if adaptive {
                        // Allow longer polling near the end of the history.
                        let limit=if tail {2048} else if n*f<=16384 {512} else {96};
                        for _ in 0..limit {
                            let pos=mark.0.load(Ordering::Acquire);
                            if pos>=unit {return pos!=usize::MAX;}
                            std::hint::spin_loop();
                        }
                    }
                    if !isolated {return wait.await_range(&mark,unit);}
                    assert!(unit<=32*parts);
                    loop {
                        let pos=mark.0.load(Ordering::Acquire);
                        if pos>=unit {return pos!=usize::MAX;}
                        thread::park_timeout(std::time::Duration::from_millis(100));
                    }
                };
                let ok=replay.drive(|frame,state|{
                    if !saving {
                        for part in 0..parts {
                            if !mark.wait(frame*parts+part+1){return false;}
                            compare(frame,state,part,parts);
                        }
                        return true;
                    }
                    // Drain complete frames. Compare the current frame in
                    // place if possible, otherwise retain at most four.
                    loop {
                        let seen=mark.0.load(Ordering::Acquire);
                        if seen==usize::MAX {return false;}
                        while oldest<frame && seen>=(oldest+1)*parts {
                            let at=(oldest%4)*n*f;
                            compare(oldest,&ring[at..at+n*f],0,1);
                            oldest+=1;
                        }
                        if oldest==frame && seen>=(frame+1)*parts {
                            compare(frame,state,0,1);
                            oldest+=1;
                            return true;
                        }
                        if frame==32 && oldest==frame {
                            for part in 0..parts {
                                let unit=frame*parts+part+1;
                                for _ in 0..512 {
                                    if mark.0.load(Ordering::Acquire)>=unit {break;}
                                    std::hint::spin_loop();
                                }
                                if !receive(unit,true){return false;}
                                compare(frame,state,part,parts);
                            }
                            oldest+=1;
                            return true;
                        }
                        if frame<32 && frame-oldest<4 {
                            let at=(frame%4)*n*f;
                            ring[at..at+n*f].copy_from_slice(state);
                            return true;
                        }
                        // When full, wake after two frames. The tail drains
                        // one frame at a time to bound completion latency.
                        let need=if frame==32 {oldest+1}else{oldest+2};
                        sleeps+=1;
                        if !receive(need*parts,frame==32){return false;}
                    }
                });
                if ok==Some(false) {break;}
                assert_eq!(ok,Some(true));
                if saving {assert_eq!(oldest,33);}
                assert_eq!(count,33*n*f);
                tx.send((if bad {2}else{0},stamp,sleeps)).unwrap();
            }
        });
        Self{epoch,progress,gate,saving,start,result,handle:Some(handle)}
    }
    fn dispatch(&self,address:usize){
        self.progress.0.store(0,Ordering::Relaxed);
        self.start.send(address).unwrap();
    }
    fn publish(&self,unit:usize){
        if self.saving {
            self.gate.publish(&self.progress,unit,self.handle.as_ref().unwrap().thread());
        }else{
            self.progress.0.store(unit,Ordering::Release);
        }
    }
    fn verdict(&self)->(i32,u64,usize){
        {
            for _ in 0..4096 {
                if let Ok(result)=self.result.try_recv(){return result;}
                std::hint::spin_loop();
            }
        }
        self.result.recv().unwrap()
    }
}
impl Drop for Trial {
    fn drop(&mut self){
        self.publish(usize::MAX);
        let _=self.start.send(usize::MAX);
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
    fn run(&mut self,mode:usize,fault:Option<(usize,usize)>)->[u64;8]{
        let f=self.fields;
        let n=self.n;
        let worker=match mode {10..=14=>mode-9,22|23=>1,24=>4,_=>0};
        let active=matches!(mode,2|10..=14);
        let parts=match mode {0|1=>0,_=>chunks(n*f)};
        let trial=&self.trials[worker];
        debug_assert_eq!(affinity(0)&self.pin,self.pin);
        let work=producer_counter();
        let c=cpu();
        let t=Instant::now();
        let base=self.history.as_mut_ptr();
        if active {trial.dispatch(base as usize);}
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
                if parts>0 && should_publish(mode,frame,part,parts) {
                    let seq=frame*parts+part+1;
                    if matches!(mode,13|14|24) {
                        trial.progress.0.store(seq,Ordering::Release);
                        if frame%4==3 && part+1==parts {
                            trial.handle.as_ref().unwrap().thread().unpark();
                        }
                    } else {
                        trial.publish(seq);
                    }
                    publications+=1;
                }
            }
        }
        let mid=t.elapsed().as_nanos() as u64;
        let (status,stamp,sleeps)=if active {trial.verdict()}else{(0,0,0)};
        let total=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        let scheduled=producer_counter()-work;
        let wake=if active {stamp.saturating_sub(t.duration_since(trial.epoch).as_nanos() as u64)}else{0};
        assert_eq!(status,if fault.is_some(){2}else{0});
        [total,total-mid,used,status as u64,publications,wake,scheduled,sleeps as u64]
    }
}

#[test]
#[ignore]
fn qualify(){
    let all=affinity(0);
    assert!(all.count_ones()>=2 && is_x86_feature_detected!("avx2"));
    let pin=1usize<<all.trailing_zeros();
    let own=core_mask(all);
    let split=all & !own;
    assert_ne!(split,0,"no second guest core");
    let other=1usize<<(63-split.leading_zeros());
    affinity(pin);
    let shard=std::env::var("SHARD").unwrap().parse::<u64>().unwrap();
    let backend=if is_x86_feature_detected!("avx512f") {"avx512"} else if is_x86_feature_detected!("avx2") {"avx2"} else {panic!("SIMD unavailable")};
    let mut output=BufWriter::new(File::create(format!("part-{shard}.jsonl")).unwrap());
    let wave=std::env::var("WAVE").unwrap().parse::<u64>().unwrap();
    let mut probes=BufWriter::new(File::create(format!("probe-{shard}.jsonl")).unwrap());
    let mut streams=BufWriter::new(File::create(format!("stream-{shard}.jsonl")).unwrap());
    let shapes=[
        ([12usize,13,17],1usize),([16,17,20],2),([17,23,29],2),([23,31,32],3),
        ([25,34,39],3),([30,32,36],4),([32,32,32],3),([32,41,48],1),
        ([12,13,17],1),([32,41,48],1),
        ([16,24,35],2),([16,24,36],2),([16,24,35],2),([16,24,36],2),
        ([18,21,28],2),([21,24,33],2),([22,25,36],2),([26,28,41],2),
        ([18,25,31],2),([21,29,36],2),([25,27,37],2),([30,31,40],2),
        ([15,11,21],1),([13,12,15],1),([15,19,25],2),([19,20,26],2),([27,26,26],3),([26,31,32],3)
    ];
    for slot in 0..shapes.len() {
        let id=(slot+shard as usize+wave as usize*11)%shapes.len();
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
            if matches!(id,2|4|12|13|16|17|19|22|24) {model["parameters"]["k"]=json!(&kappa);}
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
                22=>vec![law("k*a/(p+a*a)",json!({"a":-1}),false)],
                23=>vec![law("q*(p*a)^8/(q+a)",json!({"a":-1}),false)],
                24=>vec![law("k*(a*q)^3/(p+a)",ab,false)],
                25=>vec![law("q*(a-b)/(p+a)",ab,true)],
                26=>vec![law("q*(b*q)^3/(p+b*q)",abc,false)],
                27=>vec![law("q*(q*(a+b))^4/(p+c)",abc,false)],
                _=>unreachable!()
            };
            model["reactions"]=json!(laws);
            model["backend"]=json!("avx2");
            let data=serde_json::to_vec(&model).unwrap();
            let mut independent=EdgeReplay::from_json_shared_v1(&data).unwrap();
            assert!(independent.uses_compiler());
            let trials=[2,10,11,12,13,14].iter().map(|&kind|{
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
            assert_eq!(differences,0,"ordered trajectory must be exact");
            let replay_hash=format!("{:x}",sha.finalize());
            drop(independent);
            let bytes=unsafe{std::slice::from_raw_parts(reference.as_ptr().cast::<u8>(),reference.len()*8)};
            let digest=format!("{:x}",Sha256::digest(bytes));
            let mut seed=38001+wave*99991+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            for mode in [2usize,10,11,12,13,14] {
                for j in 0..f {
                    for (frame,site) in [(0,0),(0,n-1),(16,n-1),(16,n/2),(32,shape[2]-1),(32,n-1)] {
                        case.run(mode,Some((j*33+frame,site)));
                    }
                }
            }
            for mode in MAIN.iter().chain(PROBES.iter()).copied() {
                case.run(mode,None);
                assert!(case.history==reference);
            }
            // Balanced even-order designs. Each mode follows each other
            // mode once per cycle and occupies every position exactly once.
            for cycle in 0..13 {
                let mut modes=MAIN;shuffle(&mut modes);
                let mut orders=[0,1,2,3,4,5,6,7];shuffle(&mut orders);
                for order in orders {
                    let seq=[0usize,1,7,2,6,3,5,4].map(|v|modes[(v+order)%8]);
                    let mut row=[[0u64;8];15];
                    for m in seq {
                        row[m]=case.run(m,None);
                        assert!(case.history==reference);
                    }
                    let values=MAIN.map(|m|row[m]);
                    writeln!(output,"{}",json!([shard,shape,f,backend,digest,cycle,seq,values,all,id,replay_hash,differences,wave])).unwrap();
                }
            }
            // Same writes and copy boundaries, no verifier dispatched.
            for cycle in 0..4 {
                let mut modes=PROBES;shuffle(&mut modes);
                let mut orders=[0,1,2,3,4,5];shuffle(&mut orders);
                for order in orders {
                    let seq=[0usize,1,5,2,4,3].map(|v|modes[(v+order)%6]);
                    let mut row=[[0u64;8];25];
                    for m in seq {
                        row[m]=case.run(m,None);
                        assert!(case.history==reference);
                    }
                    writeln!(probes,"{}",json!([shard,wave,id,cycle,seq,PROBES.map(|m|row[m])])).unwrap();
                }
            }
            probes.flush().unwrap();
            // Four consecutive complete histories in each timed stream.
            let mut modes=MAIN;shuffle(&mut modes);
            for turn in 0..8 {
                let sequence=[0usize,1,7,2,6,3,5,4].map(|v|modes[(v+turn)%8]);
                for mode in sequence {
                    case.run(mode,None);
                    assert!(case.history==reference);
                    let c=cpu();
                    let t=Instant::now();
                    let mut waits=0;
                    for _ in 0..4 {
                        let result=case.run(mode,None);
                        assert_eq!(result[3],0);
                        waits+=result[7];
                    }
                    let elapsed=t.elapsed().as_nanos() as u64;
                    let used=cpu()-c;
                    assert!(case.history==reference);
                    writeln!(streams,"{}",json!([shard,wave,id,turn,mode,elapsed,used,waits,all,own,pin,other])).unwrap();
                }
            }
            streams.flush().unwrap();
            output.flush().unwrap();
            println!("VB038 {shard} {n} {f} {backend} {digest}");
        }
    }
}
