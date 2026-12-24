// Appended to filter.rs in a disposable checkout for access to internal decisions.
#[test]
fn qualification_013() {
    use std::collections::HashMap;
    use crate::Evaluator;
    assert!(enabled());
    let data=std::fs::read("inputs").unwrap();
    let truth=std::fs::read("oracle.bin").unwrap();
    assert_eq!(data.len(),32_000_000);
    assert_eq!(truth.len(),1_000_000);
    let mut results=Vec::new();
    let mut routes=Vec::new();
    let names=HashMap::from([("X".into(),0),("Y".into(),1),("Z".into(),2),("K".into(),3)]);
    for (g,rhs) in ["1","2","0.1","10000","1/3","X+Y-Z","X*Y+Z","(X-Y)/Z","(X+Y)^2","abs(X-Y)*0.1+Z/3"].iter().enumerate() {
        let formula=if g<5 {format!("(X-Y)^2 <= {rhs}")} else {format!("{rhs} <= K")};
        let p=Plan::parse(&formula,&names).unwrap();
        let mut runs=vec![];
        assert_eq!(Squares::collect(&mut runs,&p),g<5);
        let doc=if g<5 {
            let cols:Vec<_>=(0..16).map(|i|format!("V{i}")).collect();
            let checks:Vec<_>=(0..8).map(|i|serde_json::json!({"type":"expression",
                "formula":format!("(V{i}-V{})^2 <= {rhs}",8+i)})).collect();
            serde_json::json!({"modelHash":"x","species":cols,"checks":checks})
        } else {
            serde_json::json!({"modelHash":"x","species":["X","Y","Z","K"],
                "checks":[{"type":"expression","formula":formula}]})
        };
        let evaluator=Evaluator::from_json(&doc.to_string()).unwrap();
        let mut fast=0;
        for j in 0..100000 {
            let i=g*100000+j;
            let mut row=[0.;4];
            for k in 0..4 {
                let start=32*i+8*k;
                row[k]=f64::from_le_bytes(data[start..start+8].try_into().unwrap());
            }
            let reference=truth[i]==0;
            assert_eq!(p.accepts(&row).unwrap(),Some(reference),"exact {i}");
            let (out,decision)=if g<5 {
                let r=&runs[0];
                let mut v=[0.;16];
                v[j%8]=row[0];
                v[8+j%8]=row[1];
                assert_eq!(r.lane(row[0],row[1]),reference,"scalar {i}");
                let d=(row[0]-row[1]).abs();
                (evaluator.evaluate_conc(0.,&v),if d<r.lo {Some(true)} else if d>r.hi {Some(false)} else {None})
            } else {
                (evaluator.evaluate_conc(0.,&row),p.filter(&row,&mut vec![]))
            };
            if let Some(ok)=decision { fast+=1; assert_eq!(ok,reference,"filter {i}"); }
            assert!(!out.indeterminate);
            assert_eq!(out.violated,!reference,"public {i}");
            results.push(out.violated as u8);
            routes.push(decision.is_some() as u8);
        }
        println!("MILLION {g} fast {fast} exact {}",100000-fast);
    }
    assert_eq!(results,truth);
    std::fs::write("decisions.bin",results).unwrap();
    std::fs::write("routes.bin",routes).unwrap();
}
