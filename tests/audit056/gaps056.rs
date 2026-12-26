
// VERIBIOTA-056. Build in the independent gap diagnostic checkout only.
// Synthetic waits, no production traffic. Reuse the frozen Case and Trial.
impl Case {
    fn gap_pair056(&mut self,mode:usize,other:&mut Vec<f64>,us:u64)->([Row;2],u64,u64) {
        assert!(self.n*self.fields<=SMALL);
        let start=cpu();
        self.keep_ready=true;
        let first=self.run(mode,None);
        let between=Instant::now();
        self.keep_ready=false;
        std::mem::swap(&mut self.history,other);
        // The request has not been sent. The worker may already be polling.
        if us!=0 {
            let target=std::time::Duration::from_micros(us);
            if us>=1000 {thread::sleep(target);}
            while between.elapsed()<target {std::hint::spin_loop();}
        }
        let pause=between.elapsed().as_nanos() as u64;
        let mut second=self.run(mode,None);
        let cost=cpu()-start;
        let gap=cost-first[2]-second[2];
        second[2]+=gap;
        second[19]=gap;
        assert_eq!(first[18],0);
        assert_eq!(second[18]!=0,policy(mode,self.n*self.fields).1);
        assert!(second[18]<=POLLS as u64+1);
        std::mem::swap(&mut self.history,other);
        ([first,second],pause,cost)
    }
}
#[test]
#[ignore]
fn gaps056(){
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
    let mut output=BufWriter::new(File::create(format!("gaps-{shard}.jsonl")).unwrap());
    assert!(shard < 3);
    let shapes=[
        ([12usize,13,17],1usize),([16,17,20],2),([17,23,29],2),([23,31,32],3),
        ([25,34,39],3),([30,32,36],4),([32,32,32],3),([32,41,48],1),
        ([12,13,17],1),([32,41,48],1),
        ([16,24,35],2),([16,24,36],2),([16,24,35],2),([16,24,36],2),
        ([18,21,28],2),([21,24,33],2),([22,25,36],2),([26,28,41],2),
        ([18,25,31],2),([21,29,36],2),([25,27,37],2),([30,31,40],2),
        ([15,11,21],1),([13,12,15],1),([15,19,25],2),([19,20,26],2),([27,26,26],3),([26,31,32],3)
    ];
    let ids=[0usize,1,8,22,23,24];
    for slot in 0..ids.len() {
        let id=ids[(slot + 2 * shard as usize) % ids.len()];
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

            assert!(n*f <= SMALL);
            let mut buf=vec![0.;33*n*f];
            case.score=true;
            // Touch both buffers and receive paths before starting.
            for mode in [4,7] {
                case.pair(mode,&mut buf);
                assert!(case.history==reference && buf==reference);
            }

            let mut seed=56001u64+shard*101+id as u64;
            let mut shuffle=|x:&mut [usize]|{
                for i in (1..x.len()).rev(){
                    seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                    x.swap(i,(seed>>32) as usize%(i+1));
                }
            };
            let gaps=[0u64,5,25,100,1000,5000];
            let mut records=Vec::with_capacity(576);
            for cycle in 0usize..8 {
                // Six balanced rows per cycle. Each pause appears in every
                // position and follows each other pause once within a row.
                let mut labels=[0usize,1,2,3,4,5];
                let mut offsets=labels;
                let mut polarity=labels;
                shuffle(&mut labels);
                shuffle(&mut offsets);
                shuffle(&mut polarity);
                for (rep,offset) in offsets.into_iter().enumerate() {
                    for step in [0usize,1,5,2,4,3] {
                        let index=labels[(offset+step)%6];
                        let us=gaps[index];
                        let modes=if (polarity[index]+rep)%2==0 {[4,7]}else{[7,4]};
                        for mode in modes {
                            let (rows,pause,cost)=case.gap_pair056(mode,&mut buf,us);
                            assert!(case.history==reference && buf==reference);
                            assert!(pause>=us*1000);
                            assert_eq!(rows[0][2]+rows[1][2],cost);
                            for row in &rows {
                                assert_eq!(row[3],0);
                                assert_eq!(row[7],(33*n*f) as u64);
                                assert_eq!(row[12],0);
                            }
                            records.push((cycle,rep,us,mode,pause,cost,rows));
                        }
                    }
                }
            }
            assert_eq!(records.len(),576);
            for (cycle,rep,us,mode,pause,cost,rows) in records {
                writeln!(output,"{}",json!([shard,id,shape,f,backend,digest,replay_hash,
                    all,own,pin,other,cycle,rep,us,mode,pause,cost,rows])).unwrap();
            }
            println!("GAPS056 {shard} {id} {backend} {digest}");
        }
    }
    output.flush().unwrap();
}
