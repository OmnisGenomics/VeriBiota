//! Test-only single-store stage. Each rate is evaluated once per plane.
//! Derivatives stay in registers until the ordered RK2 update is complete.
use super::*;

#[target_feature(enable="avx2")]
unsafe fn field<const COUNT:usize,const SECOND:bool>(
    a:&[f64],out:&mut[f64],old:&[f64],dims:[usize;3],k:usize,
    input:usize,output:usize,h:f64,factor:f64,values:&[f64],changes:[(usize,f64);2]
)->Option<()> {
    let [z,y,x]=dims;
    let size=x*y;
    // All vector loads stay in one row. A partial tail reuses four
    // input lanes, but only the not-yet-written suffix is committed.
    if x<4 || y<2 || z<2 || k>=z || input<3 || output<3 ||
        a.len()!=size*input || out.len()!=size*output || (SECOND && old.len()!=out.len()) {return None;}
    let mut rates=[values.as_ptr();2];
    let mut coeff=[_mm256_setzero_pd();2];
    for t in 0..COUNT {
        let (idx,c)=changes[t];
        rates[t]=values.get(idx*size..(idx+1)*size)?.as_ptr();
        coeff[t]=_mm256_set1_pd(c);
    }
    let up=if k==0 {1}else{k-1};
    let down=if k+1==z {z-2}else{k+1};
    let zero=_mm256_setzero_pd();
    let max=_mm256_set1_pd(f64::MAX);
    let mut bad=zero;
    let mut row=0usize;
    while row<y {
        let b=(k%input)*size+row*x;
        let l=if row==0 {b+x}else{b-x};
        let r=if row+1==y {b-x}else{b+x};
        let u=(up%input)*size+row*x;
        let v=(down%input)*size+row*x;
        let target=(k%output)*size+row*x;
        let mut end=0;
        while end<x {
            let i=end.min(x-4);
            let load=|offset:usize|_mm256_loadu_pd(a.as_ptr().add(offset+i));
            let center=load(b);
            let left=if i==0 {_mm256_permute4x64_pd::<0b10_01_00_01>(center)}else{load(b-1)};
            let right=if i+4==x {_mm256_permute4x64_pd::<0b10_11_10_01>(center)}else{load(b+1)};
            let sum=_mm256_add_pd(_mm256_add_pd(_mm256_add_pd(left,right),_mm256_add_pd(load(l),load(r))),_mm256_add_pd(load(u),load(v)));
            let lap=_mm256_sub_pd(sum,_mm256_mul_pd(_mm256_set1_pd(6.),center));
            let mut slope=_mm256_mul_pd(_mm256_set1_pd(factor),lap);
            for t in 0..COUNT {
                let rate=_mm256_loadu_pd(rates[t].add(row*x+i));
                slope=_mm256_add_pd(slope,_mm256_mul_pd(coeff[t],rate));
            }
            let mut result=_mm256_add_pd(center,_mm256_mul_pd(_mm256_set1_pd(h),slope));
            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NGE_UQ>(result,zero));
            bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(result,max));
            if SECOND {
                result=_mm256_mul_pd(_mm256_set1_pd(0.5),_mm256_add_pd(_mm256_loadu_pd(old.as_ptr().add(target+i)),result));
                bad=_mm256_or_pd(bad,_mm256_cmp_pd::<_CMP_NLE_UQ>(result,max));
            }
            let dest=out.as_mut_ptr().add(target+i);
            if i==end {_mm256_storeu_pd(dest,result);}
            else {
                let mask=_mm256_cmpgt_epi64(_mm256_set_epi64x(4,3,2,1),_mm256_set1_epi64x((end-i) as i64));
                _mm256_maskstore_pd(dest,mask,result);
            }
            end=i+4;
        }
        row+=1;
    }
    (_mm256_movemask_pd(bad)==0).then_some(())
}

pub(in super::super) struct Workspace {
    volume:Vec<f64>,
    values:Vec<f64>,
    changes:Vec<Vec<(usize,f64)>>,
}
impl EdgeReplay {
    pub(in super::super) fn workspace050(&self)->Option<Workspace>{
        let k=self.kernel.as_ref()?;
        let mut changes=vec![Vec::new();k.factors.len()];
        for (index,rate) in k.rates.iter().enumerate(){
            for &(j,c) in &rate.changes {
                let list=changes.get_mut(j)?;
                list.push((index,c));
                if list.len()>2 {return None;}
            }
        }
        let cells=if k.bulk {k.dims.iter().product::<usize>()*k.rates.len()}else{0};
        Some(Workspace{volume:vec![0.;cells],values:vec![0.;k.rates.len()*k.dims[1]*k.dims[2]],changes})
    }
    pub(in super::super) fn drive050(&mut self,w:&mut Workspace,mut visit:impl FnMut(usize,&[f64])->bool)->Option<bool>{
        let kernel=self.kernel.as_mut()?;
        let z=kernel.dims[0];
        kernel.state.copy_from_slice(&self.plan.initial);
        if !visit(0,&kernel.state){return Some(false);}
        for (frame,&(steps,h)) in self.plan.steps.iter().enumerate(){
            for _ in 0..steps {
                // Streaming first and second stages. Retain only k-1, k and k+1.
                let mut filled=0;
                for k in 0..z {
                    while filled<(k+2).min(z) {
                        stage::<false>(&kernel.state,&mut kernel.ring,&[],kernel.dims,filled,z,3,h,&kernel.factors,&kernel.rates,kernel.compiled.as_deref()?,&mut kernel.slots,w)?;
                        filled+=1;
                    }
                    stage::<true>(&kernel.ring,&mut kernel.next,&kernel.state,kernel.dims,k,3,z,h,&kernel.factors,&kernel.rates,kernel.compiled.as_deref()?,&mut kernel.slots,w)?;
                }
                std::mem::swap(&mut kernel.state,&mut kernel.next);
            }
            if !visit(frame+1,&kernel.state){return Some(false);}
        }
        Some(true)
    }
}
fn stage<const SECOND:bool>(a:&[f64],out:&mut[f64],old:&[f64],dims:[usize;3],k:usize,
    input:usize,output:usize,h:f64,factors:&[f64],rates:&[Rate],tapes:&[Tape],slots:&mut [[f64;64]],w:&mut Workspace)->Option<()>{
    let size=dims[1]*dims[2];
    let pos=k%input*size;
    if rates.len()!=tapes.len(){return None;}
    for (index,(rate,tape)) in rates.iter().zip(tapes).enumerate(){
        let values=&mut w.values[index*size..(index+1)*size];
        // Kernel construction checked AVX2 and the compiled expression layout.
        unsafe{tape.values050(rate,a,values,size,pos,k,input,slots)?;}
    }
    for (j,&factor) in factors.iter().enumerate(){
        let src=&a[j*input*size..(j+1)*input*size];
        let dest=&mut out[j*output*size..(j+1)*output*size];
        let prev=if SECOND {&old[j*output*size..(j+1)*output*size]}else{&[]};
        let list=&w.changes[j];
        let mut changes=[(0,0.);2];
        changes[..list.len()].copy_from_slice(list);
        macro_rules! apply {($count:literal)=>{unsafe{
            field::<$count,SECOND>(src,dest,prev,dims,k,input,output,h,factor,&w.values,changes)?
        }}}
        match list.len(){0=>apply!(0),1=>apply!(1),2=>apply!(2),_=>return None}
    }
    Some(())
}

#[test]
fn reflected_tail_and_domain(){
    if !is_x86_feature_detected!("avx2"){return;}
    for x in 4..=41 {
        let n=x*3;
        let input=vec![1.;n*3];
        let mut out=vec![f64::NAN;n*3];
        let rates=vec![2.;n];
        for z in 0..3 {
            unsafe{field::<1,false>(&input,&mut out,&[],[3,3,x],z,3,3,0.125,0.25,&rates,[(0,-1.),(0,0.)])}.unwrap();
        }
        assert!(out.iter().all(|v|*v==0.75));
        for value in [f64::NAN,f64::INFINITY,9.] {
            let mut damaged=rates.clone();
            damaged[n-1]=value;
            assert!(unsafe{field::<1,false>(&input,&mut out,&[],[3,3,x],1,3,3,0.125,0.25,&damaged,[(0,-1.),(0,0.)])}.is_none());
        }
    }
}

// VERIBIOTA-051. Evaluate rates for the entire volume before updating
// any field. The only selection rule is the original shared-tape cutoff.
impl EdgeReplay {
    pub(in super::super) fn volume_enabled051(&self)->bool {
        self.kernel.as_ref().is_some_and(|k|k.bulk)
    }
    pub(in super::super) fn drive051(
        &mut self, w:&mut Workspace, mut visit:impl FnMut(usize,&[f64])->bool
    )->Option<bool> {
        if !self.kernel.as_ref()?.bulk {return self.drive050(w,visit);}
        let k=self.kernel.as_mut()?;
        k.state.copy_from_slice(&self.plan.initial);
        if !visit(0,&k.state){return Some(false);}
        let tapes=k.compiled.as_deref()?;
        for (frame,&(steps,h)) in self.plan.steps.iter().enumerate() {
            for _ in 0..steps {
                volume::<false>(&k.state,&mut k.ring,&[],k.dims,h,&k.factors,&k.rates,tapes,&mut k.slots,w)?;
                volume::<true>(&k.ring,&mut k.next,&k.state,k.dims,h,&k.factors,&k.rates,tapes,&mut k.slots,w)?;
                std::mem::swap(&mut k.state,&mut k.next);
            }
            if !visit(frame+1,&k.state){return Some(false);}
        }
        Some(true)
    }
}

fn volume<const SECOND:bool>(
    a:&[f64],out:&mut[f64],old:&[f64],dims:[usize;3],h:f64,factors:&[f64],
    rates:&[Rate],tapes:&[Tape],slots:&mut [[f64;64]],w:&mut Workspace
)->Option<()> {
    let [z,y,x]=dims;
    let sites=z*y*x;
    if rates.len()!=tapes.len() || w.volume.len()!=sites*rates.len() {return None;}
    for ((rate,tape),dest) in rates.iter().zip(tapes).zip(w.volume.chunks_exact_mut(sites)) {
        // Flatten only pointwise inputs. State fields and coefficient fields
        // both start at site zero. AVX2 was checked by the compiler.
        unsafe {tape.values050(rate,a,dest,sites,0,0,1,slots)?;}
    }
    for (j,&factor) in factors.iter().enumerate() {
        let src=&a[j*sites..(j+1)*sites];
        let dest=&mut out[j*sites..(j+1)*sites];
        let prev=if SECOND {&old[j*sites..(j+1)*sites]}else{&[]};
        let list=&w.changes[j];
        let mut changes=[(0,0.);2];
        for (ptr,&(index,c)) in changes.iter_mut().zip(list) {*ptr=(index*z,c);}
        // The stencil still sees all three physical axes. Rate storage is
        // reaction-major, with consecutive XY planes for each reaction.
        macro_rules! apply {($count:literal)=>{{
            for plane in 0..z {
                unsafe {field::<$count,SECOND>(src,dest,prev,dims,plane,z,z,h,factor,&w.volume,changes)?;}
                for item in &mut changes[..$count] {item.0+=1;}
            }
        }}}
        match list.len() {0=>apply!(0),1=>apply!(1),2=>apply!(2),_=>return None}
    }
    Some(())
}
