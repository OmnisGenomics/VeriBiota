//! Test-only replay against an already complete, immutable history.
use super::*;

#[test]
#[ignore]
fn complete_history(){
    let all=affinity(0);
    assert!(is_x86_feature_detected!("avx2"));
    let own=core_mask(all);
    let split=all & !own;
    assert_ne!(split,0);
    let pin=1usize<<all.trailing_zeros();
    let other=1usize<<(63-split.leading_zeros());
    affinity(pin);
    let mut output=BufWriter::new(File::create("complete.jsonl").unwrap());
    writeln!(output,"{}",json!(["host",all,own,pin,other])).unwrap();
    for (shape,seed) in [([13usize,12,15],24usize),([14,13,17],42)] {
        let n=shape.iter().product::<usize>();
        let initial:Vec<f64>=(0..n).map(|j|0.25+((j*7919+123+seed*41)%4096) as f64/4096.).collect();
        let model=json!({"version":1,"backend":"avx2","shape":shape,"spacing":[1,1,1],"endpoint":true,
            "labels":vec![1;n],"volumes":{"v":1},"interfaces":{},
            "species":[{"domain":"v","name":"a","diffusion":0.25,"initial":&initial}],
            "parameters":{"p":0.5,"q":0.25},"times":(0..33).map(|x|x as f64/256.).collect::<Vec<_>>(),
            "max_step":0.005,"reactions":[{"domain":"v","formula":"q*(p*a)^8/(q+a)",
                                            "changes":{"a":-1},"reversible":false}]});
        let plan=Spatial::build(serde_json::from_value(model).unwrap()).unwrap();
        let trial=Trial::new(plan,n,1,other);
        let mut case=Case{keep_ready:false,fused:false,shape,fields:1,n,initial,state:vec![0.;n],tmp:vec![0.;n],end:vec![0.;n],
            history:vec![0.;33*n],trial,pin,id:23,kappa:vec![],leads:[0;8],learning:[Learning::default();5],
            diagnose:false,produced:[0;9],score:false,audit_probe:false};
        case.run(0,None);
        let mut sha=Sha256::new();
        for v in &case.history {sha.update(v.to_le_bytes());}
        let digest=format!("{:x}",sha.finalize());
        let trial=&case.trial;
        trial.dispatch(16,0);
        assert_eq!(trial.verdict()[3],0);
        trial.publish(33);
        let check=|fused:bool,exact:bool|{
            let command=(if fused {FUSE}else{0}) | (4+usize::from(exact));
            trial.dispatch(command,case.history.as_ptr() as usize);
            let r=trial.verdict();
            assert_eq!(r[7],(33*n) as u64);
            assert_eq!(r[3],0);
            assert_eq!(r[21],if fused {64}else{0});
            assert!(r[8]>0 && r[23]>0);
            r
        };
        let audit=[check(false,true),check(true,true)];
        writeln!(output,"{}",json!(["case",shape,digest,audit])).unwrap();
        for i in 0..32 {check(i%2!=0,false);}
        let mut data=Vec::with_capacity(2048);
        for block in 0..512 {
            let flip=block%2!=0;
            for fused in [flip,!flip,!flip,flip]{
                data.push((block,fused,check(fused,false)));
            }
        }
        for record in data {writeln!(output,"{}",json!(record)).unwrap();}
        output.flush().unwrap();
        println!("ISOLATED060 {n} {digest}");
    }
}
