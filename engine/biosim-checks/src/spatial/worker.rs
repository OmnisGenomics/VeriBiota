//! Single producer, persistent live consumer. No ownership of the host history.
use super::{Model, Spatial};
use std::panic::catch_unwind;
use std::slice;
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::thread::{self, JoinHandle};

enum Command {
    Bind(Vec<usize>),
    Ready(usize),
    End,
}

pub struct Worker {
    send: Option<SyncSender<Command>>,
    verdict: Receiver<i32>,
    thread: Option<JoinHandle<()>>,
    frames: usize,
    sites: usize,
    fields: usize,
    block: usize,
    active: bool,
    failed: bool,
    published: usize,
}

impl Worker {
    fn send(&self, message: Command) -> bool {
        self.send.as_ref().is_some_and(|tx| tx.send(message).is_ok())
    }

    fn shutdown(&mut self) {
        self.send.take();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn consume(plan: Spatial, rx: Receiver<Command>, result: SyncSender<i32>) {
    let n = plan.lengths[0];
    while let Ok(Command::Bind(bases)) = rx.recv() {
        let mut ready = 0;
        let mut ended = false;
        let mut mismatch = false;
        let status = plan.drive(|frame, state| {
            if frame >= ready {
                match rx.recv() {
                    Ok(Command::Ready(end)) => ready = end,
                    _ => {
                        ended = true;
                        return false;
                    }
                }
            }
            // The single producer validates each frontier before sending.
            // The channel synchronizes completed writes. Never materialize
            // even a shared slice over the unpublished part of a history.
            if frame >= ready {
                return false;
            }
            for (&base, expected) in bases.iter().zip(state.chunks_exact(n)) {
                let values = unsafe { slice::from_raw_parts((base as *const f64).add(frame*n), n) };
                for (&v, &x) in values.iter().zip(expected) {
                    mismatch |= !((v >= 0.) & ((v-x).abs() <= 1e-10));
                }
            }
            true
        });
        // Drain any unconsumed notifications even on undefined arithmetic.
        if !ended {
            while let Ok(Command::Ready(_)) = rx.recv() {}
        }
        let code = if status != Some(true) { 1 } else if mismatch { 2 } else { 0 };
        if result.send(code).is_err() {
            break;
        }
    }
}

/// # Safety
/// Provide len readable bytes. Pass zero for automatic batching.
#[no_mangle]
pub unsafe extern "C" fn veribiota_worker_new(data: *const u8, len: usize, block: usize) -> *mut Worker {
    if data.is_null() || len == 0 || len > 64*1024*1024 || block > 10001 {
        return std::ptr::null_mut();
    }
    catch_unwind(|| {
        let m: Model = serde_json::from_slice(slice::from_raw_parts(data,len)).ok()?;
        if m.cache_reference || m.workers > 1 || m.tile_planes != 0 {
            return None;
        }
        let plan = Spatial::build(m).ok()?;
        spawn_worker(plan,block)
    }).ok().flatten().unwrap_or(std::ptr::null_mut())
}

fn spawn_worker(plan: Spatial, block:usize)->Option<*mut Worker> {
        plan.dense.as_ref()?;
        let fields = plan.lengths.len();
        let sites = plan.lengths[0];
        let frames = plan.steps.len()+1;
        let block = match (block,sites) {
            (0,0..=1024) => 12,
            (0,1025..=8192) => 8,
            (0,_) => 4,
            (b,_) => b,
        }.min(frames);
        let (send,rx) = sync_channel(8);
        let (result,verdict) = sync_channel(1);
        let thread = thread::Builder::new().name("spatial-replay".into())
            .spawn(move || consume(plan,rx,result)).ok()?;
        Some(Box::into_raw(Box::new(Worker {
            send:Some(send),verdict,thread:Some(thread),fields,sites,frames,block,
            active:false,failed:false,published:0,
        })))
}

#[derive(Debug,PartialEq)]
enum Execution {
    Inline,
    Batch(usize),
    Stream,
}

fn select(dense:bool, values:usize, steps:usize, frames:usize)->Execution {
    // Keep tiny jobs and models without a streaming kernel on the caller.
    if !dense || frames<=4 || values.saturating_mul(steps)<=32768 {
        return Execution::Inline;
    }
    if values>=32768 {
        return Execution::Stream;
    }
    // Aim for 256 KiB per handoff, with at least two handoffs.
    let batch=(32768/values).clamp(4,12).min(frames.div_ceil(2));
    Execution::Batch(batch)
}

/// # Safety
/// Provide len readable bytes and distinct writable output slots. A successful
/// call transfers one handle. Dispatch using the returned tag and free once.
#[no_mangle]
pub unsafe extern "C" fn veribiota_adaptive_new(
    data:*const u8,len:usize,inline:*mut *mut Spatial,worker:*mut *mut Worker
)->i32{
    if inline.is_null() || worker.is_null(){return 0}
    *inline=std::ptr::null_mut();
    *worker=std::ptr::null_mut();
    if data.is_null() || len==0 || len>64*1024*1024 {return 0}
    let created=catch_unwind(||{
        let m:Model=serde_json::from_slice(slice::from_raw_parts(data,len)).ok()?;
        construct(m)
    }).ok().flatten();
    if let Some((tag,spatial_handle,worker_handle))=created {
        *inline=spatial_handle;
        *worker=worker_handle;
        tag
    }else{0}
}

#[cfg(test)]
mod tests {
    use super::{select, Execution::*};
    #[test]
    fn frozen_boundaries() {
        assert_eq!(select(true,1024,32,33),Inline);
        assert_eq!(select(true,1025,32,33),Batch(12));
        assert_eq!(select(true,4160,32,33),Batch(7));
        assert_eq!(select(true,32767,32,33),Batch(4));
        assert_eq!(select(true,32768,32,33),Stream);
        assert_eq!(select(false,195360,32,33),Inline);
        assert_eq!(select(true,10000,16,4),Inline);
        assert_eq!(select(true,10000,16,5),Batch(3));
    }
}

/// # Safety
/// Use a live handle exclusively. Supply count readable pointers and lengths.
/// Each aligned allocation must stay live through finish or worker destruction.
/// Only the unpublished suffix may be modified. Returns batch size, zero on error.
#[no_mangle]
pub unsafe extern "C" fn veribiota_worker_begin(w:*mut Worker, fields:*const *const f64,
    lengths:*const usize,count:usize)->usize {
    let Some(w) = w.as_mut() else {return 0};
    if w.active {
        w.failed = true;
        return 0;
    }
    if fields.is_null() || lengths.is_null() || count != w.fields {return 0}
    let mut bases = Vec::with_capacity(count);
    for i in 0..count {
        let p = *fields.add(i);
        if p.is_null() || !p.is_aligned() || *lengths.add(i) != w.sites*w.frames {return 0}
        bases.push(p as usize);
    }
    if !w.send(Command::Bind(bases)) {return 0}
    w.active = true;
    w.failed = false;
    w.published = 0;
    w.block
}

/// # Safety
/// Use one producer. All frames before end must now be complete and immutable.
#[no_mangle]
pub unsafe extern "C" fn veribiota_worker_publish(w:*mut Worker,end:usize)->i32 {
    let Some(w) = w.as_mut() else {return 1};
    if !w.active || w.failed || end != (w.published+w.block).min(w.frames)
        || end <= w.published || !w.send(Command::Ready(end)) {
        w.failed = true;
        return 1;
    }
    w.published=end;
    0
}

/// # Safety
/// Keep bound buffers alive until return, including on cancellation.
#[no_mangle]
pub unsafe extern "C" fn veribiota_worker_finish(w:*mut Worker)->i32 {
    let Some(w) = w.as_mut() else {return 1};
    if !w.active {return 1}
    w.active = false;
    if w.send(Command::End) {
        if let Ok(code) = w.verdict.recv() {
            return if w.failed || w.published != w.frames {1} else {code};
        }
    }
    w.shutdown();
    1
}

/// # Safety
/// Pass null or a unique live handle. Bound allocations must survive the call.
#[no_mangle]
pub unsafe extern "C" fn veribiota_worker_free(w:*mut Worker) {
    if !w.is_null() {drop(Box::from_raw(w))}
}

fn construct(m: Model) -> Option<(i32, *mut Spatial, *mut Worker)> {
        if m.cache_reference || m.workers>1 || m.tile_planes!=0{return None}
        let plan=Spatial::build(m).ok()?;
        let steps=plan.steps.iter().map(|&(n,_)|n).sum();
        match select(plan.dense.is_some(),plan.initial.len(),steps,plan.steps.len()+1){
            Execution::Inline=>Some((1,Box::into_raw(Box::new(plan)),std::ptr::null_mut())),
            Execution::Batch(b)=>Some((2,std::ptr::null_mut(),spawn_worker(plan,b)?)),
            Execution::Stream=>Some((3,std::ptr::null_mut(),spawn_worker(plan,4)?)),
        }
}

mod arrays;
