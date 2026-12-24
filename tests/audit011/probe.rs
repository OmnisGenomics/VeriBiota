// Appended to expression.rs only in the isolated qualification checkout.
#[test]
fn qualification_011() {
    use crate::{PlanCache, Snapshot};
    use std::time::Instant;
    let input = std::fs::read_to_string("boundary.txt").unwrap();
    let mut lines = input.lines();
    let mut decisions = Vec::new();
    let mut depths = Vec::new();
    let mut plans = PlanCache::new(8);
    let names = HashMap::from([("X".into(),0),("K".into(),1)]);
    for (group,source) in ["sqrt(X) < K","sqrt(X) < K","sqrt(X) < K",
        "exp(X) < 1+X+K*X^2","log(1+X) < X-K*X^2",
        "sin(X) < X-K*X^3","cos(X) < 1-K*X^2"].iter().enumerate() {
        let p = Plan::parse(source,&names).unwrap();
        let json = serde_json::json!({"modelHash":"test","species":["X","K"],
            "checks":[{"type":"expression","formula":source}]}).to_string();
        let engine = plans.load(&json).unwrap();
        let mut counts = [0;5];
        for _ in 0..if group < 3 {320} else {10} {
            let data: Vec<[f64;2]> = (0..1000).map(|_| {
                let (x,k) = lines.next().unwrap().split_once(' ').unwrap();
                [x.parse().unwrap(),k.parse().unwrap()]
            }).collect();
            let rows: Vec<_> = data.iter().map(|v| Snapshot { t:0., counts:None, conc:Some(v) }).collect();
            let results = engine.evaluate_batch(&rows);
            assert_eq!(results.len(),1000);
            for (v,r) in data.iter().zip(results) {
                let mut depth = 4;
                for (i,run) in [Plan::bounded::<128>,Plan::bounded::<256>,Plan::bounded::<512>,Plan::bounded::<1024>].iter().enumerate() {
                    if let Some(ok) = run(&p,v).unwrap() {
                        assert_eq!(ok,!r.violated);
                        depth = i;
                        break;
                    }
                }
                counts[depth] += 1;
                depths.push(depth as u8);
                decisions.push(if r.indeterminate {2} else {r.violated as u8});
            }
        }
        println!("BOUNDARY group {group} {counts:?}");
    }
    assert_eq!(lines.next(),None);
    let truth = std::fs::read("oracle.bin").unwrap();
    assert_eq!(decisions.len(),1000000);
    let errors = decisions.iter().zip(&truth).filter(|(a,b)| a!=b).count();
    println!("BOUNDARY errors including unresolved {errors}");
    std::fs::write("decisions.bin",decisions).unwrap();
    std::fs::write("depths.bin",depths).unwrap();
    assert_eq!(errors,0);

    let formula = "sin(X)^2+sin(X)^2+sin(X)^2+sin(X)^2 < 5";
    let fast = Plan::parse(formula,&names).unwrap();
    let bare = Plan::parse("sin(X)^2 < 5",&names).unwrap();
    let mut tree = bare.0;
    for _ in 0..3 {
        tree = Node::Pair(Op::Add,Box::new(tree),Box::new(Plan::parse("sin(X)^2 < 5",&names).unwrap().0));
    }
    let slow = Plan(tree,bare.1,bare.2,true,0);
    for p in [&slow,&fast] {
        let now = Instant::now();
        for i in 1..=10000 { assert_eq!(p.accepts(&[i as f64 / 10000.]).unwrap(),Some(true)); }
        println!("REUSE slots {} ns {}",p.4, now.elapsed().as_nanos()/10000);
    }
}
