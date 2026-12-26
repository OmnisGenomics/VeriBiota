//! Experimental kernels used only by the 041 benchmark.
use super::*;

#[target_feature(enable="avx2")]
unsafe fn stencil041(a:&[f64],out:&mut[f64],
    [z,y,x]:[usize;3],k:usize,input:usize,output:usize,factors:&[f64]){
    let size=x*y;
    let count=1;
    for k in k..k+count {
    let pos=(k%input)*size;
    let dst=(k%output)*size;
    let up=if k==0 {1}else{k-1};
    let down=if k+1==z {z-2}else{k+1};
    for (j,&factor) in factors.iter().enumerate(){
        let origin=j*input*size;
        let base=origin+pos;
        for row in 0..y {
            let b=base+row*x;
            let l=if row==0 {b+x}else{b-x};
            let r=if row+1==y {b-x}else{b+x};
            let u=origin+(up%input)*size+row*x;
            let v=origin+(down%input)*size+row*x;
            let target=j*output*size+dst+row*x;
            let mut i=0;
            if x>=4 {
                // Loads span exactly four columns. Permute the boundary
                // neighbor instead of touching storage outside the row.
                while i<x {
                    // Overwrite the shared lanes with identical derivatives.
                    i=i.min(x-4);
                    let load=|offset:usize|_mm256_loadu_pd(a.as_ptr().add(offset+i));
                    let center=load(b);
                    let left=if i==0 {_mm256_permute4x64_pd::<0b10_01_00_01>(center)}else{load(b-1)};
                    let right=if i+4==x {_mm256_permute4x64_pd::<0b10_11_10_01>(center)}else{load(b+1)};
                    let sum=_mm256_add_pd(_mm256_add_pd(_mm256_add_pd(left,right),_mm256_add_pd(load(l),load(r))),_mm256_add_pd(load(u),load(v)));
                    let lap=_mm256_sub_pd(sum,_mm256_mul_pd(_mm256_set1_pd(6.),center));
                    _mm256_storeu_pd(out.as_mut_ptr().add(target+i),_mm256_mul_pd(_mm256_set1_pd(factor),lap));
                    i+=4;
                }
            }else{
                for i in 0..x {
                    let left=if i==0 {1}else{i-1};
                    let right=if i+1==x {x-2}else{i+1};
                    out[target+i]=factor*((a[b+left]+a[b+right])+(a[l+i]+a[r+i])+(a[u+i]+a[v+i])-6.*a[b+i]);
                }
            }
        }
    }
    }
}

#[inline(always)]
fn integrate(a:&[f64],out:&mut[f64],original:Option<&[f64]>,size:usize,pos:usize,dst:usize,
    input:usize,output:usize,fields:usize,h:f64,lo:usize,len:usize)->Option<()>{
    let mut bad=false;
    for j in 0..fields {
        let start=j*output*size+dst+lo;
        let base=j*input*size+pos+lo;
        let d=&mut out[start..start+len];
        let src=&a[base..base+len];
        if let Some(old)=original {
            let prev=&old[start..start+len];
            for i in 0..len {
                let value=src[i]+h*d[i];
                bad|= !(value>=0.) | !value.is_finite();
                d[i]=0.5*(prev[i]+value);
                bad|= !d[i].is_finite();
            }
        }else{
            for i in 0..len {
                d[i]=src[i]+h*d[i];
                bad|= !(d[i]>=0.) | !d[i].is_finite();
            }
        }
    }
    (!bad).then_some(())
}

#[target_feature(enable="avx2")]
unsafe fn fused<const FULL:bool>(a:&[f64],out:&mut[f64],original:Option<&[f64]>,dims:[usize;3],k:usize,
    input:usize,output:usize,h:f64,factors:&[f64],rates:&[Rate],tapes:Option<&[Tape]>,slots:&mut [[f64;64]])->Option<()>{
    let [z,y,x]=dims;
    for plane in k..k+(if FULL {z}else{1}) {
        stencil041(a,out,dims,plane,input,output,factors);
    }
    let (size,input,output)=if FULL {(x*y*z,1,1)}else{(x*y,input,output)};
    let pos=(k%input)*size;
    let dst=(k%output)*size;
    let mut end=0;
    while end<size {
        let stop=(end+64).min(size);
        let start=stop-64;
        // A partial block may recompute rates, but commits only its new suffix.
        for (rate,tape) in rates.iter().zip(tapes?) {
            tape.block041(rate,a,out,size,pos,dst,k,input,output,slots,start,end-start)?;
        }
        integrate(a,out,original,size,pos,dst,input,output,factors.len(),h,end,stop-end)?;
        end=stop;
    }
    Some(())
}

impl Kernel {
    // Diagnostic subkernels operate on fixed valid input. They never
    // claim to produce a valid trajectory or consume the producer history.
    fn probe041(&mut self,p:&Spatial,mode:usize,mut visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        self.state.copy_from_slice(&p.initial);
        if !visit(0,&self.state){return Some(false);}
        let [z,y,x]=self.dims;
        let size=x*y;
        let tapes=self.compiled.as_deref()?;
        for (frame,&(steps,h)) in p.steps.iter().enumerate(){
            for _ in 0..steps {
                for pass in 0..2 {
                    match mode {
                        3=>for k in 0..z {
                            unsafe{stencil041(&self.state,&mut self.next,self.dims,k,z,z,&self.factors);}
                        },
                        4=>{
                            self.next.fill(0.);
                            for k in 0..z {
                                for (rate,tape) in self.rates.iter().zip(tapes){
                                    unsafe{tape.apply(rate,&self.state,&mut self.next,size,k*size,k*size,k,z,z,&mut self.slots)?;}
                                }
                            }
                        },
                        5=>{
                            // Use the immutable initial values as synthetic slopes.
                            let mut bad=false;
                            for ((d,&src),&slope) in self.next.iter_mut().zip(&self.state).zip(&p.initial) {
                                let value=src+h*slope;
                                bad|=!(value>=0.) | !value.is_finite();
                                *d=if pass==0 {value}else{0.5*(src+value)};
                                bad|= !d.is_finite();
                            }
                            if bad{return None;}
                        },
                        12=>self.next.copy_from_slice(std::hint::black_box(&self.state)),
                        _=>unreachable!()
                    }
                    std::hint::black_box(&self.next[..]);
                }
            }
            if !visit(frame+1,&self.next){return Some(false);}
        }
        Some(true)
    }
    fn run041<const TILE:usize,const FUSE:bool>(&mut self,p:&Spatial,mut visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        self.state.copy_from_slice(&p.initial);
        if !visit(0,&self.state){return Some(false);}
        let z=self.dims[0];
        for (frame,&(steps,h)) in p.steps.iter().enumerate(){
            for _ in 0..steps {
                if self.bulk && TILE==8 {
                    // The complete intermediate was allocated at plan time.
                    // All planes retain their original reflecting boundaries.
                    unsafe {
                        if FUSE {
                            fused::<true>(&self.state,&mut self.ring,None,self.dims,0,z,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        } else {
                            plane::<true>(&self.state,&mut self.ring,None,self.dims,0,z,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        }
                        if FUSE {
                            fused::<true>(&self.ring,&mut self.next,Some(&self.state),self.dims,0,z,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        } else {
                            plane::<true>(&self.ring,&mut self.next,Some(&self.state),self.dims,0,z,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        }
                    }
                    std::mem::swap(&mut self.state,&mut self.next);
                    continue;
                }
                let mut filled=0;
                for start in (0..z).step_by(TILE){
                    let stop=(start+TILE).min(z);
                    let limit=(stop+1).min(z);
                    // AVX2 was checked at compilation. The tile + two plane circular
                    // intermediate retains both neighbors of every second stage.
                    unsafe {
                        for k in filled..limit {
                            if FUSE {
                            fused::<false>(&self.state,&mut self.ring,None,self.dims,k,z,TILE+2,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        } else {
                            plane::<false>(&self.state,&mut self.ring,None,self.dims,k,z,TILE+2,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        }
                        }
                        filled=limit;
                        for k in start..stop {
                            if FUSE {
                            fused::<false>(&self.ring,&mut self.next,Some(&self.state),self.dims,k,TILE+2,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        } else {
                            plane::<false>(&self.ring,&mut self.next,Some(&self.state),self.dims,k,TILE+2,z,h,&self.factors,&self.rates,self.compiled.as_deref(),&mut self.slots)?;
                        }
                        }
                    }
                }
                std::mem::swap(&mut self.state,&mut self.next);
            }
            if !visit(frame+1,&self.state){return Some(false);}
        }
        Some(true)
    }
}


impl EdgeReplay {
    pub(in super::super) fn drive041(&mut self,mode:usize,visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        let k=self.kernel.as_mut()?;
        match mode {
            3..=5|12=>k.probe041(&self.plan,mode,visit),
            7=>k.run041::<8,true>(&self.plan,visit),
            8=>k.run041::<1,false>(&self.plan,visit),
            9=>k.run041::<4,false>(&self.plan,visit),
            10=>k.run041::<1,true>(&self.plan,visit),
            6|11=>k.run(&self.plan,visit),
            _=>unreachable!()
        }
    }
}

#[test]
fn halo_covers_both_neighbors(){
    for z in 10usize..=65 {
        for tile in [1,4,8] {
            let ring=tile+2;
            let mut indices=vec![usize::MAX;ring];
            let mut filled=0;
            for start in (0..z).step_by(tile){
                let stop=(start+tile).min(z);
                let limit=(stop+1).min(z);
                for p in filled..limit {indices[p%ring]=p;}
                filled=limit;
                for k in start..stop {
                    for i in [k.saturating_sub(1),k,(k+1).min(z-1)] {assert_eq!(indices[i%ring],i);}
                }
            }
        }
    }
}
