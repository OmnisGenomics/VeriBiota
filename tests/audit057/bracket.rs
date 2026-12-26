            // Modes 0..3 in the output correspond to bare, solver, publish,
            // and the frozen policy Both. References always use the solver.
            let modes=[8usize,0,9,7];
            let small=n*f<=SMALL;
            let count=if small {2}else{1};
            let mut histories=vec![vec![0.0;33*n*f];count*3];
            let mut states=vec![vec![0.0;n*f];count*3];
            let mut records=Vec::with_capacity(384);
            let mut serial=0usize;
            // A full warm cycle touches each buffer. The learner is inactive.
            for mode in [0,7,9,8] {
                for k in 0..(count*3) {
                    std::mem::swap(&mut case.history,&mut histories[k]);
                    std::mem::swap(&mut case.state,&mut states[k]);
                    case.run(mode,None);
                    if mode!=8 {assert!(case.history==reference);}
                    std::mem::swap(&mut case.history,&mut histories[k]);
                    std::mem::swap(&mut case.state,&mut states[k]);
                }
            }
            case.score=true;
            for cycle in 0usize..(if small {12}else{24}) {
                let mut labels=[0usize,1,2,3];
                let mut offsets=labels;
                shuffle(&mut labels);
                shuffle(&mut offsets);
                for (round,offset) in offsets.into_iter().enumerate() {
                    for (position,mode) in order55(labels,offset).into_iter().enumerate() {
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
                                if m!=8 {assert!(h==&reference);}
                                for field in 0..f {
                                    let start=(field*33+32)*n;
                                    assert_eq!(&states[slot+sub][field*n..(field+1)*n],&reference[start..start+n]);
                                }
                                let row=&triplet[leg][sub];
                                assert_eq!(row[3],0);
                                assert_eq!(row[7],if m==7 {(33*n*f) as u64}else{0});
                                assert_eq!(row[13],u64::from(m==7));
                                assert_eq!(row[4],if matches!(m,7|9) {(33*chunks(n*f)) as u64}else{0});
                                assert_eq!(row[18]!=0,sub==1 && m==7);
                            }
                        }
                        records.push((cycle,round,position,mode,costs,triplet));
                        serial+=1;
                    }
                }
            }
            assert_eq!(records.len()*count,384);
            case.score=false;
            for (cycle,round,position,mode,costs,triplet) in records {
                let rows=[&triplet[0][..count],&triplet[1][..count],&triplet[2][..count]];
                writeln!(output,"{}",json!([wave,shard,id,shape,f,backend,digest,replay_hash,all,own,pin,other,cycle,round,position,mode,costs,rows])).unwrap();
            }
            println!("PROBE057 {wave} {shard} {id} {backend} {digest}");
        }
    }
    output.flush().unwrap();
}
