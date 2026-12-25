"""Run only in a disposable checkout of engine/biosim-checks.
Create diagnostic-only sibling modules from the live worker source.
"""
from pathlib import Path
root=Path('src/spatial')
src=(root/'worker.rs').read_text()
start=src.index('        let status = plan.drive(')
stop=src.index('        if result.send(code)',start)
for name in ('empty','scan'):
    scan='' if name=='empty' else '''
            for (&base, initial) in bases.iter().zip(plan.initial.chunks_exact(n)) {
                // Matching traffic pattern, fixed initial field in place of
                // numerical replay. This control has no verification meaning.
                let values=unsafe { slice::from_raw_parts((base as *const f64).add(frame*n), n) };
                for (&v,&x) in values.iter().zip(initial) {
                    mismatch |= !((v>=0.) & ((v-x).abs()<=1e-10));
                }
            }
'''
    body='''
        for frame in 0..=plan.steps.len() {
            if frame>=ready {
                match rx.recv() {
                    Ok(Command::Ready(end)) => ready=end,
                    _=>{ended=true;break}
                }
            }
            assert!(frame<ready);
'''+scan+'''
        }
        if !ended { while let Ok(Command::Ready(_))=rx.recv() {} }
        // 3 = diagnostic completed, 4 = diagnostic saw a difference.
        let code = if ended {1} else if mismatch {4} else {3};
'''
    module='audit_'+name
    code=(src[:start]+body+src[stop:]).replace('veribiota_worker_',module+'_')
    (root/(module+'.rs')).write_text(code)
    with Path('src/spatial.rs').open('a') as f:
        f.write('\nmod '+module+';\n')
