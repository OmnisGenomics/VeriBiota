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
        .args(["--ignored","--exact","spatial::runtime062::background","--test-threads=1"])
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
    let shard=std::env::var("SHARD").unwrap().parse::<usize>().unwrap();
    assert!(shard<10);
    affinity(pin);
    let mut out=BufWriter::new(File::create(format!("soak-{shard}.jsonl")).unwrap());
    writeln!(out,"{}",json!(["host",shard,all,own,pin,other])).unwrap();
    for step in [0usize,1,5,2,4,3]{
        let arm=(step+5*shard)%6;
        let condition=arm/2;
        let id=22+arm%2;
        let (mut case,reference,digest,replay_hash)=fixture(id,pin,other);
        let mut spare=vec![0.;reference.len()];
        let mut seed=62001+7919*shard as u64+379*arm as u64;
        let mut mix=|v:&mut [usize]|{
            for i in (1..v.len()).rev(){
                seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                v.swap(i,(seed>>32) as usize%(i+1));
            }
        };
        let modes=[0usize,2,4,5];
        let mut rows=Vec::with_capacity(256);
        let pressure=match condition {1=>Some(competing(other)),2=>Some(competing(pin)),_=>None};
        let start=Instant::now();
        case.score=true;
        for m in modes {
            case.pair(m,&mut spare);
            assert!(case.history==reference && spare==reference);
        }
        for cycle in 0usize..16 {
            let mut labels=modes;
            let mut offsets=[0usize,1,2,3];
            mix(&mut labels);
            mix(&mut offsets);
            for (pos,offset) in offsets.into_iter().enumerate(){
                let order=order55(labels,offset);
                for mode in order {
                    let mut samples=Vec::<[u64;9]>::with_capacity(64);
                    let begin=cpu();
                    for _ in 0..32{
                        let pair=case.pair(mode,&mut spare);
                        assert!(case.history==reference && spare==reference);
                        for r in pair {
                            assert_eq!(r[12],0);
                            assert_eq!(r[7],if mode==0 {0}else{reference.len() as u64});
                            samples.push([r[0],r[1],r[2],r[3],r[5],r[7],r[8],r[19],r[23]]);
                        }
                    }
                    let outer=cpu()-begin;
                    assert!(outer>=samples.iter().map(|r|r[2]).sum::<u64>());
                    rows.push((cycle*4+pos,mode,outer,samples));
                }
            }
        }
        let elapsed=start.elapsed().as_nanos() as u64;
        let mut exact=[0u64;3];
        let mut rejected=[0usize;3];
        for (idx,m) in [2usize,4,5].into_iter().enumerate() {
            exact[idx]=case.execute(m,None,true)[7];
            assert_eq!(exact[idx],reference.len() as u64);
            assert!(case.history==reference);
            let n=case.n;
            for (frame,site) in [(0,0),(0,n-1),(16,n-1),(16,n/2),(32,case.shape[2]-1),
                                 (32,n-1),(1,n/2),(2,0),(27,n-1),(28,0),(29,n/2)]{
                assert_eq!(case.run(m,Some((frame,site)))[3],2);
                rejected[idx]+=1;
            }
        }
        let load=pressure.map(finish_load).unwrap_or([0;6]);
        writeln!(out,"{}",json!(["case",id,condition,digest,replay_hash,elapsed,load,exact,rejected])).unwrap();
        for row in rows {writeln!(out,"{}",json!(row)).unwrap();}
        out.flush().unwrap();
        println!("SOAK062 {shard} {id} {condition} {digest} {elapsed}");
    }
}
