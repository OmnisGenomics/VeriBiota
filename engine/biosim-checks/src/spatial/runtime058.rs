//! VERIBIOTA-058. Matched progress polling and diagnostic observer.
//! Solver, duplicate, immediate, spin, Wide, Early, Both, Pause.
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

#[test]
fn bounded_progress(){
    for limit in 1..=256 {
        let mut n=0;
        while n<limit {
            let next=progress_hint::<true>(n,limit);
            assert_eq!(next-n,if n<4 {1}else{4.min(limit-n)});
            assert_eq!(progress_hint::<false>(n,limit),n+1);
            n=next;
        }
        assert_eq!(n,limit);
    }
}

#[inline]
fn policy(mode:usize,values:usize)->(bool,bool,usize) {
    let cap=if matches!(mode,5..=7) && values>SMALL && values<=WIDE {10}else{12};
    (mode>=4 && values>WIDE, matches!(mode,6|7) && values<=SMALL, cap)
}

#[test]
fn independent_controls(){
    for n in [1,SMALL-1,SMALL,SMALL+1,32767,32768,32769,65537] {
        for m in MAIN {
            let (park,ready,cap)=policy(m,n);
            assert_eq!(park,m>=4 && n>32768);
            assert_eq!(ready,(m==6 || m==7) && n<=16384);
            assert_eq!(cap,if (5..=7).contains(&m) && (16385..=32768).contains(&n){10}else{12});
            assert!(!(park && ready));
        }
    }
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
#[test]
fn bounded_receive(){
    let (tx,rx)=sync_channel(1);
    tx.send(7).unwrap();
    assert_eq!(receive(&rx,POLLS),(7,1));
    tx.send(8).unwrap();
    assert_eq!(receive(&rx,0),(8,0));
    let worker=thread::spawn(move||receive(&rx,POLLS));
    tx.send(9).unwrap();
    let (value,count)=worker.join().unwrap();
    assert_eq!(value,9);
    assert!((1..=POLLS as u64+1).contains(&count));
}
#[test]
fn capped_learning(){
    let mut a=Learning::default();
    a.update(true,3200,1800,3200,0,10);
    assert_eq!(a.lead,10);
    a.margin(50,3200);
    assert_eq!(a.effective(),9);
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

#[test]
fn registered_wake_and_abort(){
    for unit in [1usize,usize::MAX] {
        let mark=Arc::new(Published(AtomicUsize::new(0)));
        let reader=mark.clone();
        let h=thread::spawn(move||{
            let mut b=Backoff::new();
            thread::current().unpark(); // exercise an early permit
            let ok=b.wait::<true>(&reader,1,None);
            (ok,b.parks)
        });
        let start=Instant::now();
        while mark.0.load(Ordering::Acquire)!=WAITING {
            assert!(start.elapsed().as_secs()<10);
            thread::yield_now();
        }
        exchange(&mark,unit,h.thread());
        assert_eq!(h.join().unwrap(),(unit==1,1));
    }
}
#[test]
fn published_before_registration(){
    let mut b=Backoff::new();
    let mark=Published(AtomicUsize::new(132));
    for unit in 1..=132 {assert!(b.wait::<true>(&mark,unit,None));}
    assert_eq!(b.parks,0);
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
    assert!(mark.wait::<true>(1));
    mark.0.store(usize::MAX,Ordering::Release);
    assert!(!mark.wait::<true>(3));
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

type Row=[u64;25];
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
#[test]
fn margin_expires(){
    let mut a=Learning{lead:10,..Learning::default()};
    a.margin(40,3200);
    assert_eq!(a.effective(),10);
    a.margin(41,3200);
    for _ in 0..4 {assert_eq!(a.effective(),9); a.margin(0,3200);}
    assert_eq!(a.effective(),10);
    a.lead=0;
    a.margin(500,3200);
    assert_eq!(a.effective(),0);
}
#[test]
fn learning_rules(){
    let mut a=Learning::default();
    for i in 0..96 {
        assert_eq!(a.probe(false),i<3);
        a.update(false,3200,1100,3200,0,12);
        assert_eq!(a.lead,if i<2 {0}else{10});
    }
    let mut b=Learning::default();
    b.update(true,3200,1400,3200,0,12);
    assert_eq!(b.lead,12);
    b.update(true,2800,300,3200,0,12);
    assert_eq!(b.lead,7);
    b.update(true,3000,800,3200,100,12);
    assert_eq!(b.lead,10);
    b.update(true,3000,0,3200,100,12);
    assert_eq!(b.lead,9);
    assert!(!b.probe(true));
    let mut slow=Learning::default();
    slow.update(true,3500,0,3200,100,12);
    assert_eq!(slow.lead,0);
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
    assert!(depth<=2 && (depth==0 || (size<=SMALL && parts==1 && !PROBE)));
    let mut wait=0u64;
    let mut backoff=Backoff::new();
    let mut count=0;
    let mut bad=false;
    let mut queued=0u64;
    let mut peak=0usize;
    let mut oldest=0usize;
    let mut compare=|frame:usize,state:&[f64]|{
        for part in 0..parts {
            let unit=frame*parts+part+1;
            let start=if PROBE {Some(Instant::now())}else{None};
            let ready=if route==2 && frame<31 {
                backoff.wait::<PAUSE>(mark,unit,if PROBE && instrument {Some((trace,epoch))}else{None})
            }else{mark.wait::<PAUSE>(unit)};
            if !ready {return false;}
            if let Some(t)=start {wait+=t.elapsed().as_nanos() as u64;}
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
    let mut row=[0;25];
    row[3]=if bad {2}else{0};
    row[7]=count as u64;
    row[14]=wait;
    assert_eq!(queued,0);
    row[18]=backoff.lag;
    row[19]=backoff.worst;
    row[24]=backoff.parks;
    Some(row)
}

// Diagnostic only. No pointer to the history and no access to the replay
// state. Acknowledgement code 3 is disjoint from all verification verdicts.
fn observe<const PAUSE:bool>(mark:&Published,parts:usize,park:bool)->Option<Row> {
    let mut b=Backoff::new();
    let mut row=[0;25];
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

#[test]
fn observer_never_verifies(){
    for parts in [1usize,2,4] {
        let mark=Published(AtomicUsize::new(parts*33));
        for row in [observe::<true>(&mark,parts,parts>1),observe::<false>(&mark,parts,parts>1)] {
            let r=row.unwrap();
            assert_eq!((r[3],r[7],r[16]),(OBSERVED,0,33*parts as u64));
        }
        mark.0.store(usize::MAX,Ordering::Release);
        assert!(observe::<true>(&mark,parts,parts>1).is_none());
        assert!(observe::<false>(&mark,parts,parts>1).is_none());
    }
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

struct Trial {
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
            loop {
                let ((command,address),attempt)=receive(&rx,polls);
                polls=if command & KEEP_READY!=0 {POLLS}else{0};
                let paused=command & PAUSE_BIT!=0;
                let observer=command & OBSERVE_BIT!=0;
                let kind=command & !(KEEP_READY|PAUSE_BIT|OBSERVE_BIT);
                if address==usize::MAX {break;}
                let base=address as *const f64;
                let stamp=epoch.elapsed().as_nanos() as u64;
                if kind==16 {
                    instrument=true;
                    tx.send([0;25]).unwrap();
                    continue;
                }
                assert!(kind<16);
                let cpu0=if instrument {worker_ns()}else{0};
                let work0=if instrument {producer_counter()}else{0};
                let route=kind/4;
                let depth=0;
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
                if instrument {
                    row[23]=producer_counter()-work0;
                    row[22]=worker_ns()-cpu0;
                }
                if attempt!=0 {
                    assert!(n*f<=SMALL && route==1 && polls==0);
                    row[18]=attempt;
                }
                row[5]=stamp;
                row[8]=epoch.elapsed().as_nanos() as u64-stamp;
                tx.send(row).unwrap();
            }
        });
        Self{trace,epoch,progress,start,result,handle:Some(handle)}
    }
    fn dispatch(&self,kind:usize,address:usize){
        self.start.send((kind,address)).unwrap();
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
        let mode=match mode {8|9=>6,10=>7,_=>mode};
        let active=mode>=2 && !publish_only;
        let parts=match mode {0|1=>0,_=>chunks(n*f)};
        let trial=&self.trial;
        debug_assert_eq!(affinity(0)&self.pin,self.pin);
        let timed_probe=self.audit_probe && fault.is_none() && matches!(mode,4..=7);
        let prod_start=if timed_probe {worker_ns()}else{0};
        let work=producer_counter();
        let c=cpu();
        let t=Instant::now();
        let online=self.score && mode>=3 && n*f>SMALL;
        let adaptive=true;
        let lead=if publish_only {0}else if online {self.learning[mode-3].effective()}else{self.leads[mode]};
        let probe=online && self.learning[mode-3].probe(adaptive);
        let (park,eligible,cap)=policy(mode,n*f);
        let kernel=if park {8}else if mode>=3 {4}else{0};
        let kind=kernel+if self.diagnose {2}else if probe || self.audit_probe {3}else{usize::from(exact)};
        let kind=kind | if self.keep_ready && eligible {KEEP_READY}else{0};
        let kind=kind | if mode==7 {PAUSE_BIT}else{0};
        let kind=kind | if observer {OBSERVE_BIT}else{0};
        assert!(lead<=cap && (n*f>SMALL || lead==0));
        let base=self.history.as_mut_ptr();
        let mut launch=0;
        let mut sent=0;
        let mut ready=0;
        if mode>=2 {
            // Reset before writing frame zero, never at a delayed dispatch.
            trial.progress.0.store(0,Ordering::Relaxed);
            if active && lead==0 {
                launch=t.elapsed().as_nanos() as u64;
                trial.dispatch(kind,base as usize);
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
                trial.dispatch(kind,base as usize);
                sent+=1;
            }
        }
        assert_eq!(sent,u64::from(active));
        let mid=t.elapsed().as_nanos() as u64;
        let production_work=producer_counter()-work;
        let producer_ns=if timed_probe {worker_ns()-prod_start}else{0};
        let mut row=if active {trial.verdict()}else{[0;25]};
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
        let wake=if active {stamp.saturating_sub(t.duration_since(trial.epoch).as_nanos() as u64)}else{0};
        assert_eq!(row[3],if observer {OBSERVED}else if fault.is_some(){2}else{0});
        row[0]=total;
        row[1]=total-mid;
        row[2]=used;
        row[4]=publications;
        row[5]=wake;
        row[6]=scheduled;
        row[9]=production_work;
        row[10]=launch;
        row[11]=ready;
        row[12]=lead as u64;
        row[13]=sent;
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
#[test]
fn balanced_orders(){
    fn check<const N:usize>(modes:[usize;N],order:fn([usize;N],usize)->[usize;N]){
        let mut counts=[[0usize;8];8];
        let mut pairs=[[0usize;8];8];
        for offset in 0..N {
            let seq=order(modes,offset);
            for (pos,&k) in seq.iter().enumerate(){counts[pos][k]+=1;}
            for p in seq.windows(2){pairs[p[0]][p[1]]+=1;}
        }
        for t in modes {
            for i in 0..N {assert_eq!(counts[i][t],1);}
            for u in modes {assert_eq!(pairs[t][u],usize::from(t!=u));}
        }
    }
    check(MAIN,sequence);
    check(TARGETS,order55);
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
            let plan=Spatial::build(serde_json::from_slice(&data).unwrap()).unwrap();
            let trial=Trial::new(plan,n,f,other);
            drop(model);
            let mut case=Case{keep_ready:false,shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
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
            let mut seed=55001+wave*99991+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            case.run(2,None);
            assert!(case.history==reference);
            let mut records=Vec::with_capacity(96);
            let mut seen=[[0u64;13];8];
            case.score=true;
            let small=n*f<=SMALL;
            let mut other_history=if small {vec![0.;33*n*f]}else{Vec::new()};
            let cycles=if small {6}else{12};
            for cycle in 0..cycles {
                let mut modes=MAIN;shuffle(&mut modes);
                let mut orders=MAIN;shuffle(&mut orders);
                for order in orders {
                    let seq=sequence(modes,order);
                    let mut first=[[0u64;25];8];
                    let mut second=[[0u64;25];8];
                    for m in seq {
                        if small {
                            let pair=case.pair(m,&mut other_history);
                            first[m]=pair[0];
                            second[m]=pair[1];
                            assert!(other_history==reference);
                        }else{
                            first[m]=case.run(m,None);
                        }
                        assert!(case.history==reference);
                        seen[m][first[m][12] as usize]|=1<<first[m][15];
                    }
                    records.push((cycle,seq,first));
                    if small {records.push((cycle,seq,second));}
                }
            }
            assert_eq!(records.len(),96);
            case.score=false;
            // Audit every launch step and instrumented/uninstrumented path actually used.
            let mut rejected=[0usize;8];
            let mut exact=[0u64;8];
            for mode in 2..8 {
                for lead in 0..=12 {
                    let flags=seen[mode][lead];
                    if flags==0 {continue;}
                    case.leads[mode]=lead;
                    exact[mode]+=case.execute(mode,None,true)[7];
                    assert!(case.history==reference);
                    let eligible=policy(mode,n*f).1;
                    if eligible {
                        case.prime(mode);
                        let audit=case.execute(mode,None,true);
                        assert_ne!(audit[18],0);
                        exact[mode]+=audit[7];
                        assert!(case.history==reference);
                    }
                    let boundary=lead.max(1);
                    for flag in [1u64,2] {
                        if flags&flag==0 {continue;}
                        case.audit_probe=flag==2;
                        for j in 0..f {
                            for (frame,site) in [(0,0),(0,n-1),(16,n-1),(16,n/2),(32,shape[2]-1),(32,n-1),
                                                 (boundary,n/2),(boundary+1,0),
                                                 (27,n-1),(28,0),(29,n/2)] {
                                case.run(mode,Some((j*33+frame,site)));
                                rejected[mode]+=1;
                                if eligible {
                                    case.prime(mode);
                                    let bad=case.run(mode,Some((j*33+frame,site)));
                                    assert_ne!(bad[18],0);
                                    rejected[mode]+=1;
                                }
                            }
                        }
                        case.audit_probe=false;
                    }
                }
            }
            // Diagnostic repeats use recorded leads, never update a learner, and
            // are excluded from all primary timings. Rotate policy order.
            // Enable counters only once all primary and fault runs have finished.
            case.trial.dispatch(16,0);
            assert_eq!(case.trial.verdict()[3],0);
            let indices:Vec<usize>=(0..96).filter(|i|if n*f<=SMALL {i%6!=5}else{i%4==0}).collect();
            let mut controls=Vec::new();
            case.leads[2]=0;
            for _ in 0..(indices.len()/8) {
                let mut predecessors=[0usize,2];
                shuffle(&mut predecessors);
                for pre in predecessors {
                    let mut modes=TARGETS;
                    let mut offsets=[0usize,1,2,3];
                    shuffle(&mut modes);
                    shuffle(&mut offsets);
                    for offset in offsets {
                        let order=order55(modes,offset);
                        let index=indices[controls.len()];
                        let delay=records[index].2[4][12] as usize;
                        for k in TARGETS {case.leads[k]=delay.min(policy(k,n*f).2);}
                        let mut pairs=[[[0u64;25];2];4];
                        for (pos,mode) in order.into_iter().enumerate() {
                            if small {
                                case.audit_probe=true;
                                pairs[pos]=case.pair(mode,&mut other_history);
                                case.audit_probe=false;
                                assert!(case.history==reference && other_history==reference);
                                continue;
                            }
                            for (j,k) in [pre,mode].into_iter().enumerate() {
                                // Time publication checks separately from scored histories.
                                case.audit_probe=matches!(k,4..=7);
                                let row=case.run(k,None);
                                case.audit_probe=false;
                                assert_eq!(row[3],0);
                                assert_eq!(row[7],if k>=2 {(33*n*f) as u64}else{0});
                                assert!(case.history==reference);
                                if policy(k,n*f).0 {assert!(row[24]<=31*chunks(n*f) as u64);}else{assert_eq!(row[24],0);}
                                pairs[pos][j]=row;
                            }
                        }
                        controls.push((order,if small {8}else{pre},pairs));
                    }
                }
            }
            assert_eq!(controls.len(),indices.len());
            case.diagnose=true;
            for (index,(cycle,seq,row)) in records.into_iter().enumerate(){
                let mut times=[[[0u64;3];9];6];
                if index%8==7 {
                    for offset in 0..6 {
                        let mode=2+(offset+index/8+id+shard as usize)%6;
                        case.leads[mode]=row[mode][12] as usize;
                        case.run(mode,None);
                        assert!(case.history==reference);
                        times[mode-2]=case.trial.trace.record(case.produced);
                    }
                }
                let trace=if index%8==7 {Some(&times)}else{None};
                let matched=indices.binary_search(&index).ok().map(|slot|&controls[slot]);
                writeln!(output,"{}",json!([shard,shape,f,backend,digest,cycle,seq,row,all,id,replay_hash,differences,wave,own,pin,other,exact,rejected,index,[0,0],trace,matched])).unwrap();
            }
            output.flush().unwrap();
            println!("VB058 {shard} {n} {f} {backend} {digest}");
        }
    }
}

#[test]
#[ignore]
fn bracket058(){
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
    let wave=std::env::var("WAVE").unwrap().parse::<u64>().unwrap();
    assert!((6..=7).contains(&wave) && shard<10);
    let mut output=BufWriter::new(File::create(format!("probe-{wave}-{shard}.jsonl")).unwrap());
    // Hold the dispatch schedule fixed across all four active treatments.
    let mut delays=[[0usize;96];28];
    let mut seen=[[false;96];28];
    let raw=std::fs::read_to_string(format!("part-{shard}.jsonl")).unwrap();
    for line in raw.lines() {
        let row:serde_json::Value=serde_json::from_str(line).unwrap();
        assert_eq!(row[0].as_u64(),Some(shard));
        assert_eq!(row[12].as_u64(),Some(wave));
        let c=row[9].as_u64().unwrap() as usize;
        let i=row[18].as_u64().unwrap() as usize;
        assert!(!seen[c][i]);
        seen[c][i]=true;
        delays[c][i]=row[7][6][12].as_u64().unwrap() as usize;
    }
    drop(raw);
    assert!(seen.iter().flatten().all(|&v|v));
    let shapes=[
        ([12usize,13,17],1usize),([16,17,20],2),([17,23,29],2),([23,31,32],3),
        ([25,34,39],3),([30,32,36],4),([32,32,32],3),([32,41,48],1),
        ([12,13,17],1),([32,41,48],1),
        ([16,24,35],2),([16,24,36],2),([16,24,35],2),([16,24,36],2),
        ([18,21,28],2),([21,24,33],2),([22,25,36],2),([26,28,41],2),
        ([18,25,31],2),([21,29,36],2),([25,27,37],2),([30,31,40],2),
        ([15,11,21],1),([13,12,15],1),([15,19,25],2),([19,20,26],2),([27,26,26],3),([26,31,32],3)
    ];
    let ids=[0usize,8,9,14,15,19,22,23,24,25];
    for slot in 0..ids.len() {
        let id=ids[(slot+shard as usize+wave as usize*3)%ids.len()];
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
            let plan=Spatial::build(serde_json::from_slice(&data).unwrap()).unwrap();
            let trial=Trial::new(plan,n,f,other);
            drop(model);
            let mut case=Case{keep_ready:false,shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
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
            let mut seed=58001+wave*99991+shard*101+id as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            // Solver, publication, observe, observe with pauses, Both, Pause.
            let modes=[0usize,8,9,10,6,7];
            let small=n*f<=SMALL;
            let count=if small {2}else{1};
            let mut histories=vec![vec![0.0;33*n*f];count*3];
            let mut states=vec![vec![0.0;n*f];count*3];
            let mut records=Vec::with_capacity(576);
            let mut serial=0usize;
            // A full warm cycle touches each buffer. The learner is inactive.
            for mode in modes {
                for k in 0..(count*3) {
                    std::mem::swap(&mut case.history,&mut histories[k]);
                    std::mem::swap(&mut case.state,&mut states[k]);
                    case.run(mode,None);
                    assert!(case.history==reference);
                    std::mem::swap(&mut case.history,&mut histories[k]);
                    std::mem::swap(&mut case.state,&mut states[k]);
                }
            }
            case.score=false;
            for cycle in 0usize..(if small {8}else{16}) {
                let mut labels=[0usize,1,2,3,4,5];
                let mut offsets=labels;
                shuffle(&mut labels);
                shuffle(&mut offsets);
                for (round,offset) in offsets.into_iter().enumerate() {
                    let order=[0usize,1,5,2,4,3].map(|v|labels[(v+offset)%6]);
                    let index=(6*cycle+round)*count;
                    let delay=delays[id][index];
                    assert!(delay<=policy(6,n*f).2 && (!small || (delay==0 && delays[id][index+1]==0)));
                    case.leads[6]=delay;
                    case.leads[7]=delay;
                    for (position,mode) in order.into_iter().enumerate() {
                        let mut triplet=[[[0u64;25];2];3];
                        let mut costs=[0u64;3];
                        // Distinct preallocated output areas keep references adjacent.
                        // Rotate their roles and audit every output after the bracket.
                        for leg in 0usize..3 {
                            let m=if leg==1 {modes[mode]}else{0};
                            let slot=((serial+leg)%3)*count;
                            std::mem::swap(&mut case.history,&mut histories[slot]);
                            std::mem::swap(&mut case.state,&mut states[slot]);
                            let outer=cpu();
                            case.keep_ready=small;
                            let first=case.run(m,None);
                            case.keep_ready=false;
                            triplet[leg][0]=first;
                            if small {
                                std::mem::swap(&mut case.history,&mut histories[slot+1]);
                                std::mem::swap(&mut case.state,&mut states[slot+1]);
                                let mut second=case.run(m,None);
                                let cost=cpu()-outer;
                                let gap=cost-first[2]-second[2];
                                second[2]+=gap;
                                second[19]=gap;
                                triplet[leg][1]=second;
                                costs[leg]=cost;
                                std::mem::swap(&mut case.history,&mut histories[slot+1]);
                                std::mem::swap(&mut case.state,&mut states[slot+1]);
                            } else {
                                costs[leg]=first[2];
                            }
                            std::mem::swap(&mut case.history,&mut histories[slot]);
                            std::mem::swap(&mut case.state,&mut states[slot]);
                        }
                        for leg in 0..3 {
                            let m=if leg==1 {modes[mode]}else{0};
                            let slot=((serial+leg)%3)*count;
                            for sub in 0..count {
                                let h=&histories[slot+sub];
                                assert!(h==&reference);
                                for field in 0..f {
                                    let start=(field*33+32)*n;
                                    assert_eq!(&states[slot+sub][field*n..(field+1)*n],&reference[start..start+n]);
                                }
                                let row=&triplet[leg][sub];
                                let observer=matches!(m,9|10);
                                let verified=matches!(m,6|7);
                                let active=observer || verified;
                                let units=(33*chunks(n*f)) as u64;
                                assert_eq!(row[3],if observer {OBSERVED}else{0});
                                assert_eq!(row[7],if verified {(33*n*f) as u64}else{0});
                                assert_eq!(row[16],if observer {units}else{0});
                                assert_eq!(row[13],u64::from(active));
                                assert_eq!(row[12],if active {delay as u64}else{0});
                                assert_eq!(row[4],if m!=0 {units}else{0});
                                assert_eq!(row[18]!=0,sub==1 && active);
                            }
                        }
                        records.push((cycle,round,position,mode,costs,triplet));
                        serial+=1;
                    }
                }
            }
            assert_eq!(records.len()*count,576);
            case.score=false;
            for (cycle,round,position,mode,costs,triplet) in records {
                let rows=[&triplet[0][..count],&triplet[1][..count],&triplet[2][..count]];
                writeln!(output,"{}",json!([wave,shard,id,shape,f,backend,digest,replay_hash,all,own,pin,other,cycle,round,position,mode,costs,rows])).unwrap();
            }
            println!("PROBE058 {wave} {shard} {id} {backend} {digest}");
        }
    }
    output.flush().unwrap();
}
