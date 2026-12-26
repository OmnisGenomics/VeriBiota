//! Public synthetic workload. No Studio dependency.
use biosim_checks::spatial::{*,worker::*};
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

struct Case {
    shape:[usize;3], fields:usize, n:usize, initial:Vec<f64>,
    state:Vec<f64>,tmp:Vec<f64>,end:Vec<f64>,history:Vec<f64>,
    plans:[*mut Spatial;2], w:*mut Worker,
}
impl Drop for Case {
    fn drop(&mut self){unsafe{
        veribiota_worker_free(self.w);
        for p in self.plans {veribiota_spatial_free(p);}
    }}
}
impl Case {
    fn run(&mut self,mode:usize,fault:Option<usize>)->[u64;4]{
        let f=self.fields;
        let n=self.n;
        let lengths=[33*n;3];
        let mut bases=[std::ptr::null();3];
        let base=self.history.as_mut_ptr();
        for j in 0..f {bases[j]=unsafe{base.add(j*33*n)};}
        let c=cpu();
        let t=Instant::now();
        let batch=if mode==4 {
            let b=unsafe{veribiota_worker_begin(self.w,bases.as_ptr(),lengths.as_ptr(),f)};
            assert!(b>0); b
        }else{34};
        self.state.copy_from_slice(&self.initial);
        for frame in 0..33 {
            if frame>0 {
                stage(&self.state,&mut self.tmp,self.shape,f);
                stage(&self.tmp,&mut self.end,self.shape,f);
                for (v,&y) in self.state.iter_mut().zip(&self.end){*v=(*v+y)*0.5;}
            }
            // Write only the unpublished frame. Allocations never move until finish.
            for j in 0..f {
                let offset=(j*33+frame)*n;
                unsafe{
                    let dst=base.add(offset);
                    std::ptr::copy_nonoverlapping(self.state.as_ptr().add(j*n),dst,n);
                    if fault==Some(j*33+frame) {
                        *dst=if frame==16 {f64::NAN}else{*dst+1e-6};
                    }
                }
            }
            if mode==4 && ((frame+1)%batch==0 || frame==32) {
                assert_eq!(unsafe{veribiota_worker_publish(self.w,frame+1)},0);
            }
        }
        let mid=t.elapsed().as_nanos() as u64;
        let status=unsafe{match mode {
            2|3=>veribiota_spatial_verify(self.plans[mode-2],bases.as_ptr(),lengths.as_ptr(),f),
            4=>veribiota_worker_finish(self.w),
            _=>0,
        }};
        let total=t.elapsed().as_nanos() as u64;
        let used=cpu()-c;
        assert_eq!(status,if fault.is_some(){2}else{0});
        [total,total-mid,used,status as u64]
    }
}

fn main(){
    let shard=std::env::args().nth(1).unwrap().parse::<u64>().unwrap();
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
            let mut plans=[std::ptr::null_mut();2];
            let mut w=std::ptr::null_mut();
            for (i,name) in ["portable",backend].iter().enumerate() {
                model["backend"]=json!(name);
                let data=serde_json::to_vec(&model).unwrap();
                unsafe{
                    plans[i]=veribiota_spatial_new(data.as_ptr(),data.len());
                    assert!(!plans[i].is_null());
                    if i==1 {w=veribiota_worker_new(data.as_ptr(),data.len(),0);assert!(!w.is_null());}
                }
            }
            drop(model);
            let mut case=Case{shape,fields:f,n,initial,state:vec![0.;f*n],tmp:vec![0.;f*n],end:vec![0.;f*n],
                history:vec![0.;33*n*f],plans,w};
            case.run(0,None);
            let reference=case.history.clone();
            let bytes=unsafe{std::slice::from_raw_parts(reference.as_ptr().cast::<u8>(),reference.len()*8)};
            let digest=format!("{:x}",Sha256::digest(bytes));
            for mode in 2..5 {
                for j in 0..f {for frame in [0,16,32]{case.run(mode,Some(j*33+frame));}}
            }
            for mode in 0..5 {case.run(mode,None);assert!(case.history==reference);}
            let mut seed=27001+shard*101+n as u64+f as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            for cycle in 0..10 {
                let mut modes=[0,1,2,3,4];shuffle(&mut modes);
                let mut orders=[0,1,2,3,4,5,6,7,8,9];shuffle(&mut orders);
                for order in orders {
                    let mut seq=[0usize,1,4,2,3].map(|v|modes[(v+order)%5]);
                    if order>=5{seq.reverse();}
                    let mut row=[[0u64;4];5];
                    for id in seq {
                        row[id]=case.run(id,None);
                        assert!(case.history==reference);
                    }
                    writeln!(output,"{}",json!([shard,n,f,backend,digest,cycle,seq,row])).unwrap();
                }
            }
            output.flush().unwrap();
            println!("VB027 {shard} {n} {f} {backend} {digest}");
        }
    }
}
