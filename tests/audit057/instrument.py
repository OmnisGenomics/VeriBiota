"""Build only the separate bracket diagnostic, from the frozen 055 test module."""
import hashlib
from pathlib import Path
import shutil
import json
import subprocess
import sys

def change(text, before, after):
    assert text.count(before) == 1, before
    return text.replace(before, after)

def instrument(raw):
    raw=raw.replace(b'\r\n',b'\n')
    assert hashlib.sha256(raw).hexdigest() == '92e6d821193f74dde0776fbd0d8a5f8b8f227de56c2449b0b57cd566a6711341'
    original=raw.decode()
    # Keep all producer paths in the same function. Modes 8 and 9 are internal
    # to the diagnostic binary and can never dispatch a verification command.
    a=original.index('    fn execute(&mut self')
    b=original.index('// Within a cycle',a)
    body=original[a:b]
    body=change(body,'''        assert!(mode<8);
        let active=mode>=2;''','''        assert!(mode<10);
        let bare=mode==8;
        let idle=mode==9;
        let mode=if bare {0} else if idle {7} else {mode};
        let active=mode>=2 && !idle;''')
    body=change(body,'let online=self.score && mode>=3','let online=active && self.score && mode>=3')
    body=change(body,'let chunks=parts.max(1);','if bare {continue;}\n            let chunks=parts.max(1);')
    # Share the original fixture, replay audit, pinning and worker setup.
    prefix=original[original.index('#[test]\n#[ignore]\nfn qualify()'):original.index('            case.run(2,None);',original.index('let mut seed=55001'))]
    prefix=change(prefix,'fn qualify()', 'fn bracket057()')
    prefix=change(prefix,'    let mut output=BufWriter::new(File::create(format!("part-{shard}.jsonl")).unwrap());\n','')
    prefix=change(prefix,'    let shapes=[','''    assert!((4..=5).contains(&wave) && shard<10);
    let mut output=BufWriter::new(File::create(format!("probe-{wave}-{shard}.jsonl")).unwrap());
    let shapes=[''')
    prefix=change(prefix,'''    for slot in 0..shapes.len() {
        let id=(slot+shard as usize+wave as usize*11)%shapes.len();''','''    let ids=[0usize,9,14,15,22,23,24,25];
    for slot in 0..ids.len() {
        let id=ids[(slot+shard as usize+wave as usize*3)%ids.len()];''')
    prefix=change(prefix,'55001+wave*99991+shard*101+n as u64+f as u64','57001+wave*99991+shard*101+id as u64')
    suffix=Path(__file__).with_name('bracket.rs').read_text(encoding='utf8')
    return original[:a]+body+original[b:]+'\n'+prefix+suffix

def build():
    path=Path('engine/biosim-checks/src/spatial/runtime055.rs')
    raw=path.read_bytes()
    generated=instrument(raw)
    print('PROBE SOURCE', hashlib.sha256(generated.encode()).hexdigest())
    try:
        path.write_bytes(generated.encode())
        crate=Path('engine/biosim-checks')
        result=subprocess.run(['cargo','test','--lib','--release','--locked','--no-run','--message-format=json-render-diagnostics'],cwd=crate,stdout=subprocess.PIPE,check=True)
        bins=[x['executable'] for x in map(json.loads,result.stdout.splitlines()) if x.get('executable')]
        assert len(bins)==1
        exe=Path(bins[0])
        shutil.copy2(exe,crate/('bracket057'+exe.suffix))
    finally:
        path.write_bytes(raw)
if __name__=='__main__':
    build()
