//! Test-only VERIBIOTA-069, generated from 061. Modes 4 and 5 share Wide scheduling,
//! and modes 6 and 7 share Both scheduling. Only 5 and 7 enable fusion.
//! Trial setup, the solver and learner come from the 058 benchmark.
use super::edge32::{fuse060,hits060};
const FUSE:usize=256;

const MAIN:[usize;8]=[0,1,2,3,4,5,6,7];
const SMALL:usize=16384;
const WIDE:usize=32768;
const KEEP_READY:usize=32;
const POLLS:usize=1024;
const PAUSE_BIT:usize=64;
const OBSERVE_BIT:usize=128;
const OBSERVED:u64=3;

// Spend the same hint budget before yielding or registering. After the
// first four misses, check once every four hints in the Pause path.
#[inline(always)]
fn progress_hint<const PAUSE:bool>(spent:usize,limit:usize)->usize {
    let hints=if PAUSE && spent>=4 {(limit-spent).min(4)}else{1};
    for _ in 0..hints {std::hint::spin_loop();}
    spent+hints
}


#[inline]
fn policy(mode:usize,values:usize)->(bool,bool,usize) {
    let cap=if matches!(mode,6|7) && values>SMALL && values<=WIDE {10}else{12};
    (mode>=4 && values>WIDE, matches!(mode,6|7) && values<=SMALL, cap)
}


// After the first verdict only, poll for the *same policy's* second
// request. A timeout or an empty queue never constitutes a verdict.
fn receive<T>(rx:&Receiver<T>,polls:usize)->(T,u64) {
    for attempt in 1..=polls {
        match rx.try_recv() {
            Ok(command)=>return (command,attempt as u64),
            Err(std::sync::mpsc::TryRecvError::Empty)=>std::hint::spin_loop(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)=>panic!("disconnected worker"),
        }
    }
    (rx.recv().unwrap(),if polls==0 {0}else{polls as u64+1})
}
use super::{Spatial,edge32::{ordered_power_v1,EdgeReplay,Workspace}};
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
            28=>{
                let v=kappa[i]*ordered_power_v1(a[n+i]*p,7).unwrap()/(q+av);
                out[n+i]-=v;out[i]+=v;
            }
            29=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=q*(c*b)/(p+av);
                out[2*n+i]-=v;out[n+i]-=v;out[i]+=v;
                let w=kappa[i]*av/(p+c*b);
                out[i]-=w;out[n+i]+=w;
            }
            30=>{
                let v=q*ordered_power_v1(p*a[n+i],16).unwrap()/(p+av);
                out[n+i]-=v;out[i]+=v;
            }
            31=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=p*ordered_power_v1(q*(c+av),7).unwrap()/(q+b);
                out[2*n+i]-=v;out[i]-=v;out[n+i]+=v;
            }
            32=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=kappa[i]*ordered_power_v1(b,2).unwrap()/(q+c);
                out[n+i]-=v;out[2*n+i]+=v;
                let w=q*c*av;
                out[2*n+i]-=w;out[i]-=w;out[n+i]+=w;
            }
            33=>{
                let b=a[n+i];let c=a[2*n+i];let d=a[3*n+i];
                let v=p*ordered_power_v1(q*(d+b),11).unwrap();
                out[3*n+i]-=v;out[n+i]-=v;out[i]+=v;
                let w=kappa[i]*c/(q+d);
                out[2*n+i]-=w;out[i]+=w;
            }
            34=>{
                let b=a[n+i];let c=a[2*n+i];
                let v=kappa[i]*ordered_power_v1(p*c,6).unwrap()/(q+b);
                out[2*n+i]-=v;out[n+i]+=v;
                let w=q*(av*b)/(p+c*c);
                out[i]-=w;out[n+i]-=w;out[2*n+i]+=w;
            }
            35=>{
                let v=kappa[i]*ordered_power_v1(a[n+i]*q,9).unwrap()/(p+av*av);
                out[n+i]-=v;out[i]+=v;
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
    fn wait<const PAUSE:bool>(&self,unit:usize)->bool {
        let mut spins=0;
        loop {
            let seen=self.0.load(Ordering::Acquire);
            if seen>=unit {return seen!=usize::MAX;}
            if spins==8192 {thread::yield_now();spins=0;}
            spins=progress_hint::<PAUSE>(spins,8192);
        }
    }
}


// The producer either observes the waiter bit in its release exchange
// or wins the race before registration, in which case the CAS fails.
// A permit arriving before park is retained. A stale permit or a spurious
// return is harmless because the consumer always rechecks the same word.
const WAITING:usize=1usize<<63;
struct Backoff { budget:usize, parks:u64, lag:u64, worst:u64 }
impl Backoff {
    fn new()->Self {Self{budget:128,parks:0,lag:0,worst:0}}
    fn wait<const PAUSE:bool>(&mut self,mark:&Published,unit:usize,clock:Option<(&Trace,Instant)>)->bool {
        let mut spins=0;
        let mut registered=false;
        loop {
            let v=mark.0.load(Ordering::Acquire);
            if v==usize::MAX {return false;}
            if (v & !WAITING)>=unit {
                if registered {
                    self.budget=(2*self.budget).min(2048);
                    if let Some((trace,epoch))=clock {
                        let now=epoch.elapsed().as_nanos() as u64;
                        let sent=trace.publication[unit-1].load(Ordering::Relaxed) as u64;
                        assert!(sent>0 && now>=sent);
                        let lag=now-sent;
                        self.lag+=lag;
                        self.worst=self.worst.max(lag);
                    }
                } else if spins<self.budget/4 {
                    self.budget=(self.budget*3/4).max(64);
                }
                return true;
            }
            if spins<self.budget {
                spins=progress_hint::<PAUSE>(spins,self.budget);
                continue;
            }
            // Progress is monotonic, and this is the only consumer.
            if v & WAITING==0 {
                if mark.0.compare_exchange(v,v|WAITING,Ordering::AcqRel,Ordering::Acquire).is_err(){continue;}
                self.parks+=1;
                registered=true;
            }
            thread::park();
        }
    }
}
fn exchange(mark:&Published,unit:usize,worker:&thread::Thread) {
    if mark.0.swap(unit,Ordering::Release)&WAITING!=0 {worker.unpark();}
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

type Row=[u64;28];
// Estimate the number of producer steps available while a verified replay
// is not yet needed. Measure only the worker's progress checks as waiting.
#[derive(Clone,Copy,Default)]
struct Learning {
    calls:usize, samples:usize, window:[usize;3], lead:usize, strikes:usize,guard:usize
}
impl Learning {
    fn effective(&self)->usize { self.lead.saturating_sub(usize::from(self.guard>0)) }
    fn margin(&mut self,tail:u64,production:u64) {
        self.guard=if tail>production/80 {4}else{self.guard.saturating_sub(1)};
    }
    fn probe(&self,adaptive:bool)->bool {
        self.calls<3 || (adaptive && self.calls%8==0)
    }
    fn update(&mut self,adaptive:bool,elapsed:u64,waiting:u64,production:u64,tail:u64,cap:usize){
        if self.probe(adaptive) {
            let busy=elapsed.saturating_sub(waiting);
            let slack=(32u128*production.saturating_sub(busy) as u128/production.max(1) as u128) as usize;
            self.window[self.samples%3]=slack;
            self.samples+=1;
            let mut sorted=self.window;
            let n=self.samples.min(3);
            sorted[..n].sort_unstable();
            if adaptive || n==3 {
                let budget=sorted[(n-1)/2];
                self.lead=budget.saturating_sub(usize::from(!adaptive)).min(cap);
            }
        }
        if adaptive {
            if tail>production/40 {self.strikes+=1;} else {self.strikes=0;}
            if self.strikes>=2 {
                self.lead=self.lead.saturating_sub(1);
                self.strikes=0;
            }
        }
        self.calls+=1;
    }
}


// Only diagnostic histories record frame timestamps. The sender and receiver
// synchronize through the command and result channels, not the trace fields.
impl Default for Trace {
    fn default()->Self {Self {
        generated:Default::default(),compared:Default::default(),
        publication:std::array::from_fn(|_|AtomicUsize::new(0)),
    }}
}
#[repr(align(128))]
struct Trace {
    publication:[AtomicUsize;132],
    generated:[AtomicUsize;9],
    compared:[AtomicUsize;9],
}
impl Trace {
    fn record(&self,produced:[u64;9])->[[u64;3];9] {
        std::array::from_fn(|i|{
            let generated=self.generated[i].load(Ordering::Relaxed) as u64;
            let compared=self.compared[i].load(Ordering::Relaxed) as u64;
            assert!(generated>0 && compared>=generated && compared>=produced[i]);
            [produced[i],generated,compared]
        })
    }
}

fn verify<const PAUSE:bool,const EXACT:bool,const PROBE:bool,const TRACE:bool>(replay:&mut EdgeReplay,w:&mut Workspace,route:usize,base:*const f64,
    n:usize,f:usize,mark:&Published,depth:usize,ring:&mut [f64],trace:&Trace,epoch:Instant,instrument:bool)->Option<Row> {
    let parts=chunks(n*f);
    let size=n*f;
    assert!(depth<=2 && (depth==0 || (size<=SMALL && parts==1)));
    let mut wait=0u64;
    let mut backoff=Backoff::new();
    let mut count=0;
    let mut bad=false;
    let mut first=0u64;
    let mut measured=0u64;
    let mut waited_work=0u64;
    let mut compare_work=0u64;
    let mut queued=0u64;
    let mut peak=0usize;
    let mut oldest=0usize;
    let mut compare=|frame:usize,state:&[f64]|{
        for part in 0..parts {
            let unit=frame*parts+part+1;
            let start=if PROBE {Some((Instant::now(),producer_counter()))}else{None};
            let ready=if route==2 && frame<31 {
                backoff.wait::<PAUSE>(mark,unit,if PROBE && instrument {Some((trace,epoch))}else{None})
            }else{mark.wait::<PAUSE>(unit)};
            if !ready {return false;}
            if PROBE && frame==0 && part==0 {first=epoch.elapsed().as_nanos() as u64;}
            let checking=if let Some((t,w0))=start {
                let w1=producer_counter();
                let now=Instant::now();
                wait+=now.duration_since(t).as_nanos() as u64;
                waited_work+=w1-w0;
                Some((now,w1))
            }else{None};
            let lo=n*part/parts;
            let hi=n*(part+1)/parts;
            for j in 0..f {
                // The producer retains every published segment through the verdict.
                let x=unsafe{std::slice::from_raw_parts(base.add((j*33+frame)*n+lo),hi-lo)};
                let y=&state[j*n+lo..j*n+hi];
                if EXACT {
                    for (a,b) in x.iter().zip(y){bad|=a.to_bits()!=b.to_bits();}
                }else{
                    bad|=unsafe{mismatch(x,y)};
                }
                count+=hi-lo;
            }
            if let Some((t,w1))=checking {
                compare_work+=producer_counter()-w1;
                measured+=t.elapsed().as_nanos() as u64;
            }
        }
        if TRACE && frame>=24 {
            trace.compared[frame-24].store(epoch.elapsed().as_nanos() as usize,Ordering::Relaxed);
        }
        true
    };
    let visit=|frame:usize,state:&[f64]|{
        if TRACE && frame>=24 {
            trace.generated[frame-24].store(epoch.elapsed().as_nanos() as usize,Ordering::Relaxed);
        }
        if depth==0 {return compare(frame,state);}
        // Never evict a pending frame before all its fields have been checked.
        while oldest<frame {
            if frame<32 && frame-oldest<depth && mark.0.load(Ordering::Acquire)<=oldest {break;}
            let start=(oldest%depth)*size;
            if !compare(oldest,&ring[start..start+size]){return false;}
            oldest+=1;
        }
        if frame==32 || (oldest==frame && mark.0.load(Ordering::Acquire)>frame) {
            if !compare(frame,state){return false;}
            oldest+=1;
        }else{
            let start=(frame%depth)*size;
            ring[start..start+size].copy_from_slice(state);
            queued+=1;
            peak=peak.max(frame+1-oldest);
        }
        true
    };
    let ok=match route {0=>replay.drive041(11,visit),1..=2=>replay.drive051(w,visit),_=>unreachable!()};
    if ok==Some(false){return None;}
    assert_eq!(ok,Some(true));
    assert_eq!(count,33*n*f);
    assert!(peak<=depth && (depth==0 || oldest==33));
    let mut row=[0;28];
    row[3]=if bad {2}else{0};
    row[7]=count as u64;
    row[12]=first;row[14]=wait;row[15]=measured;row[17]=waited_work;row[20]=compare_work;
    assert!(queued<=32);
    row[4]=queued;
    row[18]=backoff.lag;
    row[19]=backoff.worst;
    row[24]=backoff.parks;
    Some(row)
}

// Diagnostic only. No pointer to the history and no access to the replay
// state. Acknowledgement code 3 is disjoint from all verification verdicts.
fn observe<const PAUSE:bool>(mark:&Published,parts:usize,park:bool)->Option<Row> {
    let mut b=Backoff::new();
    let mut row=[0;28];
    for frame in 0..33 {
        for part in 0..parts {
            let unit=frame*parts+part+1;
            let ready=if park && frame<31 {b.wait::<PAUSE>(mark,unit,None)}
                else {mark.wait::<PAUSE>(unit)};
            if !ready {return None;}
            row[16]+=1;
        }
    }
    row[3]=OBSERVED;
    row[24]=b.parks;
    Some(row)
}


// Accounting is enabled only after the diagnostic command arrives.
#[cfg(windows)]
fn worker_ns()->u64 {
    #[link(name="kernel32")]
    extern "system" {
        fn GetCurrentThread()->isize;
        fn GetThreadTimes(h:isize,a:*mut u64,b:*mut u64,k:*mut u64,u:*mut u64)->i32;
    }
    let (mut a,mut b,mut k,mut u)=(0,0,0,0);
    unsafe {assert_ne!(GetThreadTimes(GetCurrentThread(),&mut a,&mut b,&mut k,&mut u),0);}
    (k+u)*100
}
#[cfg(not(windows))]
fn worker_ns()->u64 {producer_counter()}

// 0 closed, 1 ready, 2 posted. One request in flight, with a mandatory verdict.
const SLOT:usize=512;
const AHEAD:usize=1024;
const OFFLINE:usize=8192;
const GENERATE:usize=16384;
const FORCE_DIRECT:usize=2048;
const SNAPSHOT:usize=4096;

#[derive(Default)]
#[repr(align(128))]
struct Offer {state:AtomicUsize,kind:AtomicUsize,address:AtomicUsize}
impl Offer {
    fn post(&self,k:usize,a:usize)->bool {
        self.kind.store(k,Ordering::Relaxed);
        self.address.store(a,Ordering::Relaxed);
        self.state.compare_exchange(1,2,Ordering::Release,Ordering::Relaxed).is_ok()
    }
    fn take(&self)->Option<((usize,usize),u64)> {
        let mut n=0;
        while n<POLLS {
            n+=1;
            if self.state.load(Ordering::Acquire)==2 {break;}
            std::hint::spin_loop();
        }
        if self.state.compare_exchange(1,0,Ordering::AcqRel,Ordering::Acquire).is_ok(){return None;}
        assert_eq!(self.state.load(Ordering::Acquire),2);
        let cmd=(self.kind.load(Ordering::Relaxed),self.address.load(Ordering::Relaxed));
        self.state.store(0,Ordering::Release);
        Some((cmd,n as u64))
    }
}
#[test]
fn slot_paths(){
    let x=Offer::default();
    assert!(!x.post(1,10));
    x.state.store(1,Ordering::Release);
    assert!(x.take().is_none());
    assert!(!x.post(2,20));
    x.state.store(1,Ordering::Release);
    assert!(x.post(3,30));
    assert_eq!(x.take(),Some(((3,30),1)));
    assert_eq!(x.state.load(Ordering::Acquire),0);
}
struct Trial {
    slot:Arc<Offer>,
    trace:Arc<Trace>,
    epoch:Instant,
    progress:Arc<Published>,
    start:SyncSender<(usize,usize)>,
    result:Receiver<Row>,
    handle:Option<JoinHandle<()>>,
}
impl Trial {
    fn new(plan:Spatial,n:usize,f:usize,mask:usize)->Self {
        let (start,rx)=sync_channel::<(usize,usize)>(1);
        let (tx,result)=sync_channel::<Row>(1);
        let progress=Arc::new(Published(AtomicUsize::new(0)));
        let mark=progress.clone();
        let epoch=Instant::now();
        let trace=Arc::new(Trace::default());
        let log=trace.clone();
        let slot=Arc::new(Offer::default());let offer=slot.clone();
        let handle=thread::spawn(move||{
            affinity(mask);
            let mut replay=EdgeReplay::compiled(plan);
            replay.enable_ordered_v1().unwrap();
            replay.share_terms();
            assert!(replay.uses_compiler());
            let mut ring=vec![0.;if n*f<=SMALL {2*n*f}else{0}];
            assert_eq!(replay.volume_enabled051(),n*f<=4096);
            let mut workspace=replay.workspace050().expect("unsupported experiment");
            let mut instrument=false;
            let mut polls=0;
            let mut forced=false;let mut armed=false;let mut meter=false;
            loop {
                let mut cost=0u64;
                let ((command,address),attempt)=if armed {
                    let begin=if meter {producer_counter()}else{0};
                    if forced {
                        // Audit only. Prevent expiry until the producer posts a fault.
                        let start=Instant::now();
                        while offer.state.load(Ordering::Acquire)==1 {
                            assert!(start.elapsed().as_secs()<10);
                            std::thread::yield_now();
                        }
                    }
                    let next=offer.take();
                    if meter {cost=producer_counter()-begin;}
                    next.unwrap_or_else(||(rx.recv().unwrap(),POLLS as u64+1))
                }else{receive(&rx,polls)};
                if command==SNAPSHOT {
                    assert!(!armed && polls==0);
                    let mut snapshot=[0;28];
                    snapshot[0]=worker_ns();snapshot[1]=producer_counter();
                    tx.send(snapshot).unwrap();
                    continue;
                }
                forced=command&FORCE_DIRECT!=0;
                let depth=if command&AHEAD!=0 {2}else{0};
                let offline=command&OFFLINE!=0;
                let generate=command&GENERATE!=0;
                let command=command & !(AHEAD|FORCE_DIRECT|OFFLINE|GENERATE);
                let dequeue=if command&3==3 {epoch.elapsed().as_nanos() as u64}else{0};
                armed=command&SLOT!=0 && command&KEEP_READY!=0;
                meter=armed && command&3==3;
                let command=command & !SLOT;
                polls=if command & KEEP_READY!=0 {POLLS}else{0};
                fuse060(command & FUSE != 0);
                let command=command & !FUSE;
                let paused=command & PAUSE_BIT!=0;
                let observer=command & OBSERVE_BIT!=0;
                let kind=command & !(KEEP_READY|PAUSE_BIT|OBSERVE_BIT);
                if address==usize::MAX {break;}
                let base=address as *const f64;
                let stamp=epoch.elapsed().as_nanos() as u64;
                if kind==16 {
                    instrument=true;
                    tx.send([0;28]).unwrap();
                    continue;
                }
                assert!(kind<16);
                let instrument=instrument || offline || kind%4==3;
                let cpu0=if instrument {worker_ns()}else{0};
                let work0=if instrument {producer_counter()}else{0};
                let route=kind/4;
                if generate {
                    // A timed generator diagnostic has no authority to accept a history.
                    assert!(offline && route==1 && depth==0);
                    let mut frames=0;
                    let ok=replay.drive051(&mut workspace,|_,state|{
                        std::hint::black_box(state);
                        frames+=1;
                        true
                    });
                    assert_eq!(ok,Some(true));assert_eq!(frames,33);
                    let mut row=[0;28];row[3]=OBSERVED;
                    row[21]=producer_counter()-work0;
                    row[23]=hits060() as u64;
                    tx.send(row).unwrap();continue;
                }
                let verdict=if observer {
                    assert!(matches!(route,1|2) && kind%4==0 && !instrument);
                    if paused {observe::<true>(&mark,chunks(n*f),route==2)}
                    else {observe::<false>(&mark,chunks(n*f),route==2)}
                } else if paused {
                    match kind%4 {
                    3=>verify::<true,false,true,false>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    0=>verify::<true,false,false,false>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    1=>verify::<true,true,false,false>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    2=>verify::<true,false,false,true>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    _=>unreachable!()
                }
                } else {
                    match kind%4 {
                    3=>verify::<false,false,true,false>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    0=>verify::<false,false,false,false>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    1=>verify::<false,true,false,false>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    2=>verify::<false,false,false,true>(&mut replay,&mut workspace,route,base,n,f,&mark,depth,&mut ring,&log,epoch,instrument),
                    _=>unreachable!()
                }
                };
                let Some(mut row)=verdict else {return;};
                // The separate instrumented traces retain scheduled work in
                // this slot. Ordinary and exact runs record fusion coverage.
                row[23]=hits060() as u64;
                if instrument {
                    row[21]=producer_counter()-work0;
                    row[22]=worker_ns()-cpu0;
                }
                // Retain wake diagnostics before the pair and dispatch fields reuse these slots.
                row[26]=row[18];row[27]=row[19];row[25]=row[24];
                row[18]=0;
                if attempt!=0 {
                    assert!(n*f<=SMALL && matches!(route,1|2) && polls==0);
                    row[18]=attempt;
                }
                row[24]=cost;
                // Keep the two disjoint scheduled-work counters before reusing slots.
                row[14]=row[17];row[15]=row[20];
                assert!(row[14]+row[15]<=row[21]);
                row[20]=dequeue;
                if armed {assert_eq!(offer.state.swap(1,Ordering::Release),0);}
                row[5]=stamp;
                row[8]=epoch.elapsed().as_nanos() as u64-stamp;
                tx.send(row).unwrap();
            }
        });
        Self{slot,trace,epoch,progress,start,result,handle:Some(handle)}
    }
    fn dispatch(&self,kind:usize,address:usize){
        self.start.send((kind,address)).unwrap();
    }
    fn snapshot(&self)->[u64;4] {
        self.dispatch(SNAPSHOT,0);
        let r=self.result.recv().unwrap();
        [worker_ns(),r[0],producer_counter(),r[1]]
    }
    fn publish(&self,unit:usize){self.progress.0.store(unit,Ordering::Release);}
    fn verdict(&self)->Row{
        for _ in 0..4096 {
            if let Ok(result)=self.result.try_recv(){return result;}
            std::hint::spin_loop();
        }
        self.result.recv().unwrap()
    }
}
impl Drop for Trial {
    fn drop(&mut self){
        exchange(&self.progress,usize::MAX,self.handle.as_ref().unwrap().thread());
        let _=self.start.send((0,usize::MAX));
        let _=self.handle.take().unwrap().join();
    }
}
struct Case {
    suspend:bool,ahead:bool,force:bool,handshake:bool,sparse:bool,
    trial:Trial, pin:usize, keep_ready:bool,
    shape:[usize;3], fields:usize, n:usize, initial:Vec<f64>,
    state:Vec<f64>,tmp:Vec<f64>,end:Vec<f64>,history:Vec<f64>,
    id:usize,kappa:Vec<f64>,leads:[usize;8],learning:[Learning;5],diagnose:bool,produced:[u64;9],score:bool,audit_probe:bool,
}
impl Case {
    // No other policy runs inside a pair. Swap preallocated buffers so
    // both outputs can be audited after the second verdict. Charge the
    // entire CPU interval, including the gap, to the same policy.
    fn pair(&mut self,mode:usize,other:&mut Vec<f64>)->[Row;2] {
        assert!(self.n*self.fields<=SMALL);
        let start=cpu();
        self.keep_ready=true;
        let first=self.run(mode,None);
        self.keep_ready=false;
        std::mem::swap(&mut self.history,other);
        let mut second=self.run(mode,None);
        let cost=cpu()-start;
        let gap=cost-first[2]-second[2];
        second[2]+=gap;
        second[19]=gap;
        assert_eq!(first[18],0);
        assert_eq!(second[18]!=0,policy(mode,self.n*self.fields).1);
        assert!(second[18]<=POLLS as u64+1);
        std::mem::swap(&mut self.history,other);
        [first,second]
    }
    fn prime(&mut self,mode:usize){
        self.keep_ready=true;
        self.run(mode,None);
        self.keep_ready=false;
    }
    fn run(&mut self,mode:usize,fault:Option<(usize,usize)>)->Row{
        self.execute(mode,fault,false)
    }
    fn execute(&mut self,mode:usize,fault:Option<(usize,usize)>,exact:bool)->Row{

        let f=self.fields;
        let n=self.n;
        assert!(mode<11);
        let publish_only=mode==8;
        let observer=matches!(mode,9|10);
        if mode>=8 {assert!(!self.score && !self.diagnose && !self.audit_probe && !exact && fault.is_none());}
        let mode=match mode {8|9=>4,10=>5,_=>mode};
        let active=mode>=2 && !publish_only;
        let parts=match mode {0|1=>0,_=>chunks(n*f)};
        let trial=&self.trial;
        debug_assert_eq!(affinity(0)&self.pin,self.pin);
        let timed_probe=self.audit_probe && fault.is_none();
        let prod_start=if timed_probe {worker_ns()}else{0};
        let work=producer_counter();
        let c=cpu();
        let t=Instant::now();
        let online=self.score && mode>=3 && n*f>SMALL;
        let adaptive=true;
        let lead=if publish_only {0}else if online {self.learning[mode-3].effective()}else{self.leads[mode]};
        let probe=online && self.learning[mode-3].probe(adaptive);
        let (park,eligible,cap)=policy(mode,n*f);
        let park=park || self.suspend;
        let kernel=if park {8}else if mode>=3 {4}else{0};
        let kind=kernel+if self.diagnose {2}else if probe || self.audit_probe {3}else{usize::from(exact)};
        let kind=kind | if self.keep_ready && eligible {KEEP_READY}else{0};
        let kind=kind | if matches!(mode,5|7) {FUSE}else{0};
        let kind=kind | if observer {OBSERVE_BIT}else{0};
        assert!(lead<=cap || (n*f<=SMALL && lead==16));
        let kind=if self.sparse {kind|PAUSE_BIT}else{kind};
        let base=self.history.as_mut_ptr();
        let mut launch=0;
        let mut posted=false;
        let mut sent_at=0;
        let kind=if self.handshake {kind|SLOT}else{kind};
        let kind=if self.ahead {kind|AHEAD}else{kind};
        let kind=if self.force && self.keep_ready {kind|FORCE_DIRECT}else{kind};

        let mut sent=0;
        let mut ready=0;
        if mode>=2 {
            // Reset before writing frame zero, never at a delayed dispatch.
            trial.progress.0.store(0,Ordering::Relaxed);
            if active && lead==0 {
                launch=t.elapsed().as_nanos() as u64;
                posted=self.handshake && !self.keep_ready && trial.slot.post(kind,base as usize);
                if !posted {trial.dispatch(kind,base as usize);}
                if timed_probe {sent_at=t.elapsed().as_nanos() as u64;}
                sent+=1;
            }
        }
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
                    if self.diagnose && frame>=24 && part+1==parts {
                        let now=trial.epoch.elapsed().as_nanos() as u64;
                        self.produced[frame-24]=now;
                    }
                    let unit=frame*parts+part+1;
                    if timed_probe {
                        trial.trace.publication[unit-1].store(trial.epoch.elapsed().as_nanos() as usize,Ordering::Relaxed);
                    }
                    if park {
                        exchange(&trial.progress,unit,trial.handle.as_ref().unwrap().thread());
                    }else{trial.publish(unit);}
                    publications+=1;
                }
            }
            if active && lead>0 && frame==lead {
                ready=publications;
                launch=t.elapsed().as_nanos() as u64;
                posted=self.handshake && !self.keep_ready && trial.slot.post(kind,base as usize);
                if !posted {trial.dispatch(kind,base as usize);}
                sent+=1;
            }
        }
        assert_eq!(sent,u64::from(active));
        let mid=t.elapsed().as_nanos() as u64;
        let production_work=producer_counter()-work;
        let producer_ns=if timed_probe {worker_ns()-prod_start}else{0};
        let mut row=if active {trial.verdict()}else{[0;28]};
        let stamp=row[5];
        if timed_probe {row[16]=producer_ns;}
        if online {
            let end=t.elapsed().as_nanos() as u64;
            let learner=&mut self.learning[mode-3];
            learner.update(adaptive,end-launch,row[14],mid,end-mid,cap);
            row[15]=u64::from(probe);
            row[16]=end;
            if mode>=3 {learner.margin(end-mid,mid);}
            row[17]=learner.effective() as u64;
            row[20]=learner.lead as u64;
            row[21]=learner.guard as u64;
        }
        let total=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        let scheduled=producer_counter()-work;
        if self.score || exact || fault.is_some() {
            let expected=if matches!(mode,5|7) {
                let expressions=match self.id {4|5|6=>2,28=>1,29=>2,30=>1,31=>1,32=>2,33=>2,34=>1,35=>0,_=>1};
                64*expressions*if n*f<=4096 {1}else{self.shape[0]}
            }else{0};
            assert_eq!(row[23],expected as u64,"unexpected fusion count on case {} mode {}",self.id,mode);
        }
        let wake=if active {stamp.saturating_sub(t.duration_since(trial.epoch).as_nanos() as u64)}else{0};
        assert_eq!(row[3],if observer {OBSERVED}else if fault.is_some(){2}else{0});
        row[0]=total;
        row[1]=total-mid;
        row[2]=used;
        row[17]=row[4];row[4]=publications;
        row[5]=wake;
        row[6]=scheduled;
        row[9]=production_work;
        row[10]=launch;
        row[11]=sent_at;
        if timed_probe {
            let origin=t.duration_since(trial.epoch).as_nanos() as u64;
            row[12]=row[12].saturating_sub(origin);
            row[20]=row[20].saturating_sub(origin);
        }
        row[13]=u64::from(posted);
        assert_eq!(ready,if lead==0 {0}else{((lead+1)*parts) as u64});
        row
    }
}

// Within a cycle each treatment occupies each position once and follows
// each other treatment exactly once. A fresh preceding run conditions every target.
const TARGETS:[usize;4]=[4,5,6,7];
fn order55(modes:[usize;4],offset:usize)->[usize;4] {
    [0usize,1,3,2].map(|v|modes[(v+offset)%4])
}
fn sequence(modes:[usize;8],offset:usize)->[usize;8] {
    [0usize,1,7,2,6,3,5,4].map(|v|modes[(v+offset)%8])
}
const SHAPES:[([usize;3],usize);36]=[
        ([12usize,13,17],1usize),([16,17,20],2),([17,23,29],2),([23,31,32],3),
        ([25,34,39],3),([30,32,36],4),([32,32,32],3),([32,41,48],1),
        ([12,13,17],1),([32,41,48],1),
        ([16,24,35],2),([16,24,36],2),([16,24,35],2),([16,24,36],2),
        ([18,21,28],2),([21,24,33],2),([22,25,36],2),([26,28,41],2),
        ([18,25,31],2),([21,29,36],2),([25,27,37],2),([30,31,40],2),
        ([15,11,21],1),([13,12,15],1),([15,19,25],2),([19,20,26],2),([27,26,26],3),([26,31,32],3),
        ([11,9,17],2),
        ([13,15,19],3),
        ([16,19,29],2),
        ([17,21,23],3),
        ([19,25,31],3),
        ([23,27,29],4),
        ([18,21,27],3),
        ([21,29,31],2)
    ];
fn fixture(id:usize,pin:usize,other:usize)->(Case,Vec<f64>,String,String) {
    let (shape,f)=SHAPES[id];
    let init_id=match id {8=>0,9=>7,12|13=>id-2,_=>id};
    let n=shape.iter().product::<usize>();
    let initial:Vec<f64>=(0..n*f).map(|j|0.25+((j*7919+123+if id==6 {0}else{(init_id+1)*41})%4096) as f64/4096.).collect();
    let species:Vec<_>=(0..f).map(|j|json!({"domain":"v","name":(["a","b","c","d"][j]),"diffusion":0.25,"initial":&initial[j*n..j*n+n]})).collect();
    let mut model=json!({"version":1,"shape":shape,"spacing":[1,1,1],"endpoint":true,
        "labels":vec![1;n],"volumes":{"v":1},"interfaces":{},"species":species,
        "parameters":{"p":0.5,"q":0.25},"times":(0..33).map(|x|x as f64/256.).collect::<Vec<_>>(),
        "max_step":0.005,"reactions":[]});
    let kappa:Vec<f64>=(0..n).map(|i|0.125+((i*73+17)%512) as f64/2048.).collect();
    if matches!(id,2|4|12|13|16|17|19|22|24|28|29|32|33|34|35) {model["parameters"]["k"]=json!(&kappa);}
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
        28=>vec![law("k*(b*p)^7/(q+a)",json!({"b":-1,"a":1}),false)],
        29=>vec![law("q*(c*b)/(p+a)",json!({"c":-1,"b":-1,"a":1}),false),law("k*a/(p+c*b)",json!({"a":-1,"b":1}),false)],
        30=>vec![law("q*(p*b)^16/(p+a)",json!({"b":-1,"a":1}),false)],
        31=>vec![law("p*(q*(c+a))^7/(q+b)",json!({"c":-1,"a":-1,"b":1}),false)],
        32=>vec![law("k*b^2/(q+c)",json!({"b":-1,"c":1}),false),law("q*c*a",json!({"c":-1,"a":-1,"b":1}),false)],
        33=>vec![law("p*(q*(d+b))^11",json!({"d":-1,"b":-1,"a":1}),false),law("k*c/(q+d)",json!({"c":-1,"a":1}),false)],
        34=>vec![law("k*(p*c)^6/(q+b)",json!({"c":-1,"b":1}),false),law("q*(a*b)/(p+c*c)",json!({"a":-1,"b":-1,"c":1}),false)],
        35=>vec![law("k*(b*q)^9/(p+a*a)",json!({"b":-1,"a":1}),false)],
        _=>unreachable!()
    };
    model["reactions"]=json!(laws);
    model["backend"]=json!("avx2");
    let data=serde_json::to_vec(&model).unwrap();
    let mut independent=EdgeReplay::from_json_shared_v1(&data).unwrap();
    assert!(independent.uses_compiler());
    let plan=Spatial::build(serde_json::from_slice(&data).unwrap()).unwrap();
    let trial=Trial::new(plan,n,f,other);
    drop(model);
    let mut case=Case{suspend:false,ahead:false,force:false,handshake:false,sparse:false,keep_ready:false,shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
        history:vec![0.;33*n*f],trial,pin,id,kappa,leads:[0;8],learning:[Learning::default();5],diagnose:false,produced:[0;9],score:false,audit_probe:false};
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
    (case,reference,digest,replay_hash)
}

#[test]
fn coverage_and_equivalence(){
    if !is_x86_feature_detected!("avx2"){return;}
    let all=affinity(0);
    let first=1usize<<all.trailing_zeros();
    let other=1usize<<(63-all.leading_zeros());
    for (id,(shape,f)) in SHAPES.into_iter().enumerate() {
        let (mut case,reference,_,_)=fixture(id,first,other);
        for mode in [4,5] {
            let r=case.execute(mode,None,true);
            assert_eq!(r[7],(33*shape.iter().product::<usize>()*f) as u64);
            assert_eq!(case.history,reference);
            for (frame,site) in [(0,0),(16,case.n/2),(32,case.n-1)] {
                assert_eq!(case.run(mode,Some((frame,site)))[3],2);
            }
        }
    }
}

// Keep competitor CPU outside the benchmark process.
#[test]
#[ignore]
fn background(){
    let Ok(mask)=std::env::var("COMPETE062") else {return;};
    let pin=mask.parse::<usize>().unwrap();
    assert_eq!(affinity(pin),pin);
    let mut state=77u64;
    let start=Instant::now();
    let base=cpu();
    let mut bursts=0u64;
    let mut active_ns=0u64;
    let scheduled=producer_counter();
    std::fs::write("ready062",b"ready").unwrap();
    loop {
        let begin=Instant::now();
        while begin.elapsed()<std::time::Duration::from_millis(5) {
            for _ in 0..512 {state=state.wrapping_mul(1664525).wrapping_add(1013904223);}
            std::hint::black_box(state);
        }
        active_ns+=begin.elapsed().as_nanos() as u64;
        bursts+=1;
        std::thread::sleep(std::time::Duration::from_millis(15));
        if std::path::Path::new("stop062").exists() {break;}
        assert!(start.elapsed().as_secs()<240);
    }
    let work=producer_counter()-scheduled;
    let used=cpu()-base;
    let wall=start.elapsed().as_nanos() as u64;
    std::fs::write("usage062",json!([pin,used,wall,bursts,work,active_ns]).to_string()).unwrap();
}

fn competing(mask:usize)->std::process::Child {
    let mut child=std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored","--exact","spatial::runtime069::background","--test-threads=1"])
        .env("COMPETE062",mask.to_string())
        .stdout(std::process::Stdio::null()).spawn().unwrap();
    let start=Instant::now();
    while !std::path::Path::new("ready062").exists(){
        assert!(start.elapsed().as_secs()<30 && child.try_wait().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    child
}

fn finish_load(mut child:std::process::Child)->[u64;6]{
    std::fs::write("stop062",b"stop").unwrap();
    assert!(child.wait().unwrap().success());
    let data:[u64;6]=serde_json::from_slice(&std::fs::read("usage062").unwrap()).unwrap();
    // Short bursts can be missed by the process CPU counter.
    // Require independently measured thread work and complete bursts.
    assert!(data[2]>0 && data[3]>0 && data[4]>0 && data[5]>=5_000_000*data[3] && data[5]<=data[2],
            "load accounting {data:?}");
    for name in ["ready062","stop062","usage062"]{std::fs::remove_file(name).unwrap();}
    data
}

#[test]
#[ignore]
fn soak(){
    assert!(is_x86_feature_detected!("avx2"));
    let all=affinity(0);
    let pin=1usize<<all.trailing_zeros();
    let own=core_mask(all);
    let split=all & !own;
    assert_ne!(split,0);
    let other=1usize<<(63-split.leading_zeros());
    let spare_p=own & !pin;
    let spare_w=split & !other;
    let third=if spare_p!=0 {1usize<<spare_p.trailing_zeros()}else{pin};
    let fourth=if spare_w!=0 {1usize<<spare_w.trailing_zeros()}else{other};
    let shard=std::env::var("SHARD").unwrap().parse::<usize>().unwrap();
    assert!(shard<10);
    affinity(pin);
    let mut out=BufWriter::new(File::create(format!("soak-{shard}.jsonl")).unwrap());
    writeln!(out,"{}",json!(["host",shard,all,own,pin,other])).unwrap();

    // Independent feedback for each treatment. A transition applies to the next pair.
    for step in [0usize,5,10,3,8,1,6,11,4,9,2,7] {
        let group=(step+shard)%12;
        let id=[22usize,23,28,29,22,23,22,23,22,23,22,23][group];
        let condition=[0usize,0,0,0,1,1,2,2,3,3,4,4][group];
        let (mut case,reference,digest,hash)=fixture(id,pin,other);
        let mut spare=vec![0.;reference.len()];
        let mut audit=Vec::new();let mut fault_routes=[0u64;3];
        case.score=true;
        for m in [2usize,7] {
            for &delay in if m==7 {&[0usize,10][..]}else{&[0usize][..]} {
                for &suspend in if m==7 {&[false,true][..]}else{&[false][..]} {
                    case.suspend=suspend;
                    let sparse=false;
                    
                    case.handshake=m==7;case.ahead=m==7;
                    case.leads[m]=delay;
                    case.sparse=sparse;
                    if m==7 {case.keep_ready=true;case.run(m,None);case.keep_ready=false;}
                    let exact=case.execute(m,None,true);
                    assert_eq!(exact[7],reference.len() as u64);
                    assert_eq!(case.history,reference);
                    let n=case.n;
                    let mut rejected=0;
                    for field in 0..case.fields {
                        for (frame,site) in [(0,0),(0,n-1),(16,n-1),(16,n/2),(32,case.shape[2]-1),
                            (32,n-1),(1,n/2),(2,0),(27,n-1),(28,0),(29,n/2)]{
                            // The injector takes a field-major frame index and a local site.
                            let routes=if m==7 {3}else{1};
                            for path in 0..routes {
                                case.force=path==1;
                                if path>0 {
                                    case.keep_ready=true;case.run(m,None);case.keep_ready=false;
                                    if path==2 {
                                        while case.trial.slot.state.load(Ordering::Acquire)!=0 {std::thread::yield_now();}
                                    }
                                }
                                case.keep_ready=m==7 && path==0;
                                let bad=case.run(m,Some((field*33+frame,site)));
                                case.keep_ready=false;case.force=false;
                                assert_eq!(bad[3],2);
                                assert_eq!(bad[13],u64::from(path==1));
                                if path==2 {assert_eq!(bad[18],1025);}
                                if m==7 {
                                    fault_routes[path]+=1;
                                    if path==0 {case.run(m,None);}
                                }
                                rejected+=1;
                            }
                        }
                    }
                    audit.push((m,delay,suspend,exact[7],rejected));
                }
            }
        }
        case.suspend=false;case.ahead=false;case.handshake=false;case.sparse=false;
        case.leads=[0;8];
        for m in [0,1,2,5]{case.pair(m,&mut spare);}
        let mut rows=Vec::new();
        let pressure=match condition {1=>Some(competing(other)),2=>Some(competing(pin)),3=>Some(competing(third)),4=>Some(competing(fourth)),_=>None};
        let start=Instant::now();
        for cycle in 0..3 {
            let mut keys=[0usize,1,2,3,4,5,6,7];
            let mut seed=69001u64+shard as u64*3571+group as u64*73+cycle as u64;
            for i in (1..8).rev(){
                seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                keys.swap(i,seed as usize%(i+1));
            }
            for offset in 0..8 {
                for delta in [0usize,1,7,2,6,3,5,4]{
                    let arm=keys[(offset+delta)%8];
                    let mode=[0usize,7,2,7,7,7,7,7][arm];
                    case.handshake=mode==7;case.ahead=mode==7;
                    case.suspend=matches!(arm,4|5|7);
                    case.leads[7]=if matches!(arm,1|4) {10}else{0};
                    case.score=true;
                    case.audit_probe=arm>=6;
                    let mut samples=Vec::new();let before=case.trial.snapshot();
                    let begin=cpu();
                    for _ in 0..16{
                        let pair=case.pair(mode,&mut spare);
                        assert!(case.history==reference && spare==reference);
                        for r in pair{
                            assert_eq!(r[7],if arm>=1 {reference.len() as u64}else{0});
                            assert_eq!(r[3],0);
                            assert_eq!(r[4],if arm==0 {0}else{33});
                            if !case.suspend {assert_eq!(r[25],0);}
                            if arm>=6 {assert!(r[20]<=r[5] && r[5]<=r[12] && r[12]<=r[0]+200);}
                            if case.handshake && r[18]!=0 {assert_eq!(r[13]==1,r[18]<=POLLS as u64);}
                            samples.push([r[0],r[1],r[2],r[3],r[5],r[7],r[8],r[19],r[23],r[10],r[11],r[20],r[12],r[13],r[18],r[24],r[17],r[6],r[9],r[14],r[15],r[21],r[25],r[26],r[27]]);
                        }
                    }
                    let outer=cpu()-begin;
                    let after=case.trial.snapshot();
                    let counters=[0usize,1,2,3].map(|i|after[i]-before[i]);
                    rows.push((cycle*8+offset,arm,outer,samples,counters));
                }
            }
        }
        let elapsed=start.elapsed().as_nanos() as u64;
        let load=pressure.map(finish_load).unwrap_or([0;6]);
        // Force timeout outside measured blocks. Charge only work in the bounded take.
        case.handshake=true;case.ahead=true;case.suspend=true;case.leads[7]=0;case.audit_probe=true;
        let mut idle=Vec::new();
        for _ in 0..8 {
            case.keep_ready=true;case.run(7,None);case.keep_ready=false;
            while case.trial.slot.state.load(Ordering::Acquire)!=0 {std::thread::yield_now();}
            let r=case.run(7,None);
            assert_eq!(r[18],1025);assert_eq!(r[13],0);
            idle.push(r[24]);
        }
        // All frames are immutable and available before dispatch. Same verifier CPU.
        assert!(case.history==reference);
        case.trial.publish(33);
        let mut completed=Vec::new();
        let modes=[0usize,4|FUSE,4|FUSE|AHEAD,3,7|FUSE,7|FUSE|AHEAD,4|FUSE|GENERATE];
        for rep in 0..35 {
            for delta in 0..7 {
                let index=(rep+shard+group+delta)%7;
                case.trial.dispatch(OFFLINE|modes[index],case.history.as_ptr() as usize);
                let r=case.trial.verdict();
                assert_eq!(r[3],if index==6 {OBSERVED}else{0});
                assert_eq!(r[7],if index==6 {0}else{reference.len() as u64});
                assert_eq!(r[4],0);
                assert!(r[21]>0);
                completed.push([index as u64,r[3],r[7],r[21],r[14],r[15],r[23]]);
            }
        }
        writeln!(out,"{}",json!(["case",id,condition,digest,hash,elapsed,load,audit,idle,fault_routes,completed])).unwrap();
        for row in rows {writeln!(out,"{}",json!(row)).unwrap();}
        out.flush().unwrap();
        println!("DONE069 {shard} {id} {condition} {digest}");
    }
}
