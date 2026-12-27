"""Generate the supplemental test harness from frozen 061."""
from pathlib import Path
from hashlib import sha256
import sys
from fixtures import extend

FROZEN = 'f04dd246600e915818e4da2dbd9f487a9dadf84a1c4bd16e788673f448505b7e'


def generate(base):
    raw=base.read_text(encoding='utf8')
    assert sha256(raw.encode()).hexdigest()==FROZEN
    s=extend(raw)
    s=s[:s.index('            // Diagnostic repeats use recorded leads')]
    def change(a,b):
        nonlocal s
        assert s.count(a)==1,a
        s=s.replace(a,b)
    change('//! Test-only VERIBIOTA-061.', '//! Test-only VERIBIOTA-062, generated from 061.')
    change('fn qualify(){','fn transfer(){')
    change('format!("part-{shard}.jsonl")','format!("extra-{shard}.jsonl")')
    change('for slot in 0..SHAPES.len() {','assert_eq!(wave,17);\n    for slot in 0..8 {')
    change('let id=(slot+shard as usize+wave as usize*11)%SHAPES.len();',
           'let id=28+(slot+shard as usize+wave as usize*11)%8;')
    s+="""
            for (index,(cycle,seq,row)) in records.into_iter().enumerate(){
                writeln!(output,"{}",json!([shard,shape,f,backend,digest,cycle,seq,row,all,id,replay_hash,differences,
                    wave,own,pin,other,exact,rejected,index,[0,0],null,null])).unwrap();
            }
            output.flush().unwrap();
            println!("EXTRA062 {shard} {id} {digest} {replay_hash}");
        }
    }
}
"""
    return s+'\n'+Path(__file__).with_name('soak.rs').read_text(encoding='utf8')


if __name__=='__main__':
    base=Path(sys.argv[1])
    content=generate(base)
    target=base.with_name('runtime062.rs')
    target.write_text(content,encoding='utf8',newline='\n')
    assert sha256(content.encode()).hexdigest()=='26305213f5a2a84a95bd7325690881b193d12fea70d79a4ad7da5cdd2d06b62c'
    print('STUDY062',sha256(content.encode()).hexdigest())
