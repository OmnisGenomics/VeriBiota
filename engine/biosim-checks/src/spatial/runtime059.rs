//! VERIBIOTA-059. Windows worker scheduling and memory controls.
//! Diagnostic only. The unmodified runtime058 test runs qualification.
//! Arm 0 Solver, 1 Publish, 2 Final, 3 Periodic, 4 Spin, 5 Private,
//! 6 Live with polling, 7 Both (the frozen adaptive wait policy).
const SMALL:usize=16384;
const KEEP_READY:usize=32;
const POLLS:usize=1024;
const OBSERVED:u64=3;
const SNAPSHOT:u64=4;
const EVERY:[usize;4]=[14,20,26,33];
const LAST:[usize;1]=[33];

fn signals(mode:usize)->&'static [usize] {
    match mode {2=>&LAST,3=>&EVERY,_=>&[]}
}

#[inline(always)]
fn progress_hint<const PAUSE:bool>(spent:usize,_:usize)->usize {
    std::hint::spin_loop();
    spent+1
}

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


// Observers receive no history pointer.
// A pre-existing permit or a spurious return just causes another check.
fn parked(mark:&Published,parts:usize,mode:usize)->Option<Row>{
    let mut row=[0;25];
    assert!(mode==2 || mode==3);
    for &frame in signals(mode){
        loop {
            let v=mark.0.load(Ordering::Acquire);
            if v==usize::MAX {return None;}
            if v>=frame*parts {break;}
            thread::park();
        }
        row[16]+=1;
    }
    row[3]=OBSERVED;
    Some(row)
}

#[test]
fn checkpoints(){
    for parts in [1,2,4] {
        for mode in [2,3] {
            let mark=Arc::new(Published(AtomicUsize::new(0)));
            let copy=mark.clone();
            let thread=thread::spawn(move||parked(&copy,parts,mode).unwrap());
            for &frame in signals(mode) {
                mark.0.store(frame*parts,Ordering::Release);
                thread.thread().unpark();
            }
            let r=thread.join().unwrap();
            assert_eq!((r[3],r[7],r[16]),(OBSERVED,0,if mode==2 {1}else{4}));
            mark.0.store(usize::MAX,Ordering::Release);
            assert!(parked(&mark,parts,mode).is_none());
        }
    }
}
#[test]
fn matched_polling(){
    for p in [1,2,4] {
        let mark=Published(AtomicUsize::new(p*33));
        let r=observe::<false>(&mark,p,false).unwrap();
        assert_eq!((r[3],r[7],r[16]),(OBSERVED,0,p as u64*33));
        assert!(signals(4).is_empty());
        assert_ne!(SNAPSHOT,OBSERVED);
    }
}
struct Trial {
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

            let mut polls=0;
            loop {
                let ((command,address),attempt)=receive(&rx,polls);
                if address==usize::MAX {break;}
                polls=if command & KEEP_READY!=0 {POLLS}else{0};
                let mode=command & !KEEP_READY;
                let stamp=epoch.elapsed().as_nanos() as u64;
                let start_work=producer_counter();
                let verdict=match mode {
                    2|3=>parked(&mark,chunks(n*f),mode),
                    4=>observe::<false>(&mark,chunks(n*f),false),
                    5..=7=>{
                        let route=if mode==7 && n*f>32768 {2}else{1};
                        // The private address is immutable for the life of the trial.
                        // The live address is read only after the release / acquire check.
                        verify::<false,false,false,false>(&mut replay,&mut workspace,route,
                          address as *const f64,n,f,&mark,0,&mut ring,&log,epoch,false)
                    },
                    _=>unreachable!(),
                };
                let Some(mut row)=verdict else {return;};
                row[23]=producer_counter()-start_work;
                if mode==5 {
                    assert_eq!(row[3],0);
                    row[3]=SNAPSHOT;
                }
                row[18]=attempt;
                row[5]=stamp;
                row[8]=epoch.elapsed().as_nanos() as u64-stamp;
                tx.send(row).unwrap();
            }
        });
        Self{epoch,progress,start,result,handle:Some(handle)}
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
    trial:Trial, keep_ready:bool,
    shape:[usize;3], fields:usize, n:usize, initial:Vec<f64>,
    state:Vec<f64>,tmp:Vec<f64>,end:Vec<f64>,history:Vec<f64>,

    id:usize,kappa:Vec<f64>,shadow:Vec<f64>,lead:usize,
}
impl Case {
    fn run(&mut self,mode:usize)->Row{
        let n=self.n;
        let f=self.fields;
        let active=mode>=2;
        let parts=if mode==0 {0}else{chunks(n*f)};
        let trial=&self.trial;
        let lead=if active {self.lead}else{0};
        assert!(lead<=12 && (n*f>SMALL || lead==0));
        let park=mode==7 && n*f>32768;
        let kind=mode | if self.keep_ready && active {KEEP_READY}else{0};
        let base=self.history.as_mut_ptr();
        let address=match mode {
            5=>{
                assert_eq!(self.shadow.len(),33*n*f);
                assert_ne!(self.shadow.as_ptr(),base as *const f64);
                self.shadow.as_ptr() as usize
            },
            6|7=>base as usize,
            _=>0,
        };
        let mut launch=0;
        let mut sent=0;
        let mut ready=0;
        let mut signals_sent=0u64;
        let work=producer_counter();
        let c=cpu();
        let t=Instant::now();
        if mode>=1 {
            // Reset before writing frame zero, never at a delayed dispatch.
            trial.progress.0.store(0,Ordering::Relaxed);
            if active && lead==0 {
                launch=t.elapsed().as_nanos() as u64;
                trial.dispatch(kind,address);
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

                    }
                }
                if parts>0 {
                    let unit=frame*parts+part+1;
                    if park {
                        exchange(&trial.progress,unit,trial.handle.as_ref().unwrap().thread());
                    }else{
                        trial.publish(unit);
                        if part+1==parts && signals(mode).contains(&(frame+1)){
                            signals_sent+=1;
                            trial.handle.as_ref().unwrap().thread().unpark();
                        }
                    }
                    publications+=1;
                }
            }
            if active && lead>0 && frame==lead {
                ready=publications;
                launch=t.elapsed().as_nanos() as u64;
                trial.dispatch(kind,address);
                sent+=1;
            }
        }
        assert_eq!(sent,u64::from(active));
        let mid=t.elapsed().as_nanos() as u64;
        let production_work=producer_counter()-work;

        let mut row=if active {trial.verdict()}else{[0;25]};
        let stamp=row[5];
        let total=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        let scheduled=producer_counter()-work;
        let wake=if active {stamp.saturating_sub(t.duration_since(trial.epoch).as_nanos() as u64)}else{0};
        assert_eq!(signals_sent,signals(mode).len() as u64);
        if mode==2 || mode==3 {row[24]=signals_sent;}
        assert_eq!(row[3],match mode {2..=4=>OBSERVED,5=>SNAPSHOT,_=>0});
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

fn sequence(modes:[usize;8],offset:usize)->[usize;8] {
    [0usize,1,7,2,6,3,5,4].map(|v|modes[(v+offset)%8])
}
#[test]
#[ignore]
fn bracket059(){
    let all=affinity(0);
    assert!(all.count_ones()>=2 && is_x86_feature_detected!("avx2"));
    let pin=1usize<<all.trailing_zeros();
    let own=core_mask(all);
    let split=all & !own;
    assert_ne!(split,0,"no second guest core");

    let sibling=own & !pin;
    assert_ne!(sibling,0,"no guest sibling for the pinned producer");
    let placements=[1usize<<(63-split.leading_zeros()),1usize<<sibling.trailing_zeros()];
    affinity(pin);
    let shard=std::env::var("SHARD").unwrap().parse::<u64>().unwrap();
    let backend=if is_x86_feature_detected!("avx512f") {"avx512"} else if is_x86_feature_detected!("avx2") {"avx2"} else {panic!("SIMD unavailable")};
    let wave=std::env::var("WAVE").unwrap().parse::<u64>().unwrap();

    assert!((8..=9).contains(&wave) && shard<10);
    let mut output=BufWriter::new(File::create(format!("probe-{wave}-{shard}.jsonl")).unwrap());
    let leads:serde_json::Value=serde_json::from_str(include_str!("../../../../tests/audit059/leads.json")).unwrap();
    let delays=&leads[wave.to_string()][shard.to_string()];
    let shapes=[
        ([12usize,13,17],1usize),([16,17,20],2),([17,23,29],2),([23,31,32],3),
        ([25,34,39],3),([30,32,36],4),([32,32,32],3),([32,41,48],1),
        ([12,13,17],1),([32,41,48],1),
        ([16,24,35],2),([16,24,36],2),([16,24,35],2),([16,24,36],2),
        ([18,21,28],2),([21,24,33],2),([22,25,36],2),([26,28,41],2),
        ([18,25,31],2),([21,29,36],2),([25,27,37],2),([30,31,40],2),
        ([15,11,21],1),([13,12,15],1),([15,19,25],2),([19,20,26],2),([27,26,26],3),([26,31,32],3)
    ];

    let reverse=std::env::var("ORDER59").unwrap().parse::<usize>().unwrap();
    assert!(reverse<=1);
    let ids=[8usize,23,24,27];
    for slot in 0..ids.len() {
        let id=ids[(slot+shard as usize+wave as usize*3)%ids.len()];
        let (shape,f)=shapes[id];
        let init_id=if id==8 {0}else{id};
        for k in 0..2 {
            let place=(k+shard as usize+wave as usize+slot+reverse)%2;
            let other=placements[place];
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

                history:vec![0.;33*n*f],trial,id,kappa,shadow:Vec::new(),lead:0};
            case.run(0);
            case.shadow=case.history.clone();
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
            let mut seed=59001+wave*99991+shard*101+id as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };

            let modes=[0usize,1,2,3,4,5,6,7];
            let small=n*f<=SMALL;
            let count=if small {2}else{1};
            let mut histories=vec![vec![0.0;33*n*f];count*3];
            let mut states=vec![vec![0.0;n*f];count*3];
            let mut records=Vec::with_capacity(256);
            let mut serial=0usize;
            // A full warm cycle touches each buffer. The learner is inactive.
            for mode in modes {
                for k in 0..(count*3) {
                    std::mem::swap(&mut case.history,&mut histories[k]);
                    std::mem::swap(&mut case.state,&mut states[k]);
                    case.run(mode);
                    assert!(case.history==reference);
                    std::mem::swap(&mut case.history,&mut histories[k]);
                    std::mem::swap(&mut case.state,&mut states[k]);
                }
            }

            for cycle in 0usize..(4/count) {
                let mut labels=modes;
                let mut offsets=labels;
                shuffle(&mut labels);
                shuffle(&mut offsets);
                for (round,offset) in offsets.into_iter().enumerate() {

                    let order=sequence(labels,offset);
                    let index=(8*cycle+round)*count;
                    let table=&delays[id.to_string()];
                    let delay=table[index].as_u64().unwrap() as usize;
                    assert!(!small || (delay==0 && table[index+1].as_u64()==Some(0)));
                    case.lead=delay;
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
                            let first=case.run(m);
                            case.keep_ready=false;
                            triplet[leg][0]=first;
                            if small {
                                std::mem::swap(&mut case.history,&mut histories[slot+1]);
                                std::mem::swap(&mut case.state,&mut states[slot+1]);
                                let mut second=case.run(m);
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

                                let units=(33*chunks(n*f)) as u64;
                                let ack=match m {2=>1,3=>4,4=>units,_=>0};
                                assert_eq!(row[3],match m {2..=4=>OBSERVED,5=>SNAPSHOT,_=>0});
                                assert_eq!(row[7],if m>=5 {(33*n*f) as u64}else{0});
                                assert_eq!(row[16],ack);
                                assert_eq!(row[13],u64::from(m>=2));
                                assert_eq!(row[12],if m>=2 {delay as u64}else{0});
                                assert_eq!(row[4],if m!=0 {units}else{0});
                                assert_eq!(row[18]!=0,sub==1 && m>=2);
                            }
                        }
                        records.push((cycle,round,position,mode,costs,triplet));
                        serial+=1;
                    }
                }
            }
            assert_eq!(records.len()*count,256);
            assert_eq!(case.shadow,reference);

            for (cycle,round,position,mode,costs,triplet) in records {
                let rows=[&triplet[0][..count],&triplet[1][..count],&triplet[2][..count]];
                writeln!(output,"{}",json!([wave,shard,id,shape,f,backend,digest,replay_hash,all,own,pin,other,cycle,round,position,mode,costs,rows,place])).unwrap();
            }
            println!("PROBE059 {wave} {shard} {id} {place} {backend} {digest}");
        }
    }
    output.flush().unwrap();
}
