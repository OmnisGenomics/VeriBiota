"""Warm completed-history control. Preserve within-block pairing and case identity."""
from pathlib import Path
from zipfile import ZipFile
from hashlib import sha256
from statistics import median,quantiles
from math import prod,isclose
import json
from replay import topology,out,q,ORACLE,CANDIDATE,FROZEN,SYSTEMS
from diagnostics import TAPE,TESTS_D
if not __debug__: raise RuntimeError('Enable assertions')
ROOT=Path(__file__).resolve().parent
DIR=ROOT/'iso'
PIN_I='290379baab214642b04ad1d81ebbd8905b660e7c'
RUN_I=52041847117
RUNTIME='f9216e8cd311991c2d7f9b7ef17070facc7d82b52c4065c6020f99da1a6f3548'
MOD='b4018535464e3e71556ca97485930c8a6d58afdf2850f880f46a9e52defad388'
def reduction(a,b):return 100*(a-b)/a
def check(r,n,fused):
    assert len(r)==25 and all(type(v)==int and v>=0 for v in r)
    assert (r[3],r[7],r[21])==(0,33*n,64*int(fused))
    assert r[5]>0 and r[8]>0 and r[23]>0
    assert not any(r[i] for i in range(25) if i not in [5,7,8,21,22,23])

def decode(path,system,digests):
    name='Linux' if system==SYSTEMS[0] else 'Windows'
    rows=[];pairs=[]
    with ZipFile(path) as z:
        assert sorted(z.namelist())==['complete.jsonl','oracle.json']
        assert json.loads(z.read('oracle.json'))['sha256']==ORACLE
        lines=iter(map(json.loads,z.read('complete.jsonl').splitlines()))
    tag,*affinity=next(lines)
    assert tag=='host'
    topology(*affinity)
    for sc,shape,digest in [('23',[13,12,15],digests[0]),('Transfer',[14,13,17],digests[1])]:
        n=prod(shape)
        label,dims,h,audits=next(lines)
        assert [label,dims,h]==['case',shape,digest] and len(audits)==2
        for arm,r in enumerate(audits):check(r,n,arm)
        elapsed=[[],[]];counter=[[],[]];diffs=[]
        for b in range(512):
            windows=[[],[]]
            for expected in [b%2,1-b%2,1-b%2,b%2]:
                index,fused,r=next(lines)
                assert index==b and type(fused)==bool and int(fused)==expected
                check(r,n,fused)
                elapsed[fused].append(r[8])
                counter[fused].append(r[23])
                windows[fused].append(r[8])
            left,right=map(sum,windows)
            diffs.append(reduction(left,right))
            pairs.append(dict(os=name,scenario=sc,block=b,first='Fused' if b%2 else 'Wide',
                              wide_ns=left,fused_ns=right,reduction=diffs[-1]))
        a,b=map(median,elapsed)
        c,d=map(median,counter)
        p,r=map(q,elapsed)
        for arr,v in zip(elapsed,(p,r)):assert len(arr)==1024 and isclose(v,quantiles(arr,n=100,method='inclusive')[94])
        rows.append(dict(os=name,scenario=sc,n=1024,wide_us=a/1000,fused_us=b/1000,wide_p95_us=p/1000,
                    fused_p95_us=r/1000,reduction=reduction(a,b),paired=median(diffs),
                    work_reduction=reduction(c,d),wins=sum(v>0 for v in diffs),blocks=512))
    assert next(lines,None) is None
    return rows,pairs

def evaluate(transfer):
    src=ROOT/'source'
    for f,h in [('runtime_control.rs',RUNTIME),('isolation.rs',MOD)]:
        assert sha256((src/f).read_text(encoding='utf8').encode()).hexdigest()==h
    assert (src/'runtime_control.rs').read_text()==(src/'runtime060.rs').read_text()+'\nmod isolation;\n'
    m=json.loads((DIR/'provenance.json').read_bytes())
    assert (m['run'],m['commit'])==(RUN_I,PIN_I)
    assert len(m['jobs'])==len(m['artifacts'])==2
    groups=[m]+[json.loads((ROOT/p/'provenance.json').read_bytes()) for p in ('wave0','wave1','diag')]
    assert len({a['id'] for q in groups for a in q['artifacts']})==62
    assert len({j['id'] for q in groups for j in q['jobs']})==68
    with ZipFile(ROOT/'wave0/results-ubuntu-24.04-0.zip') as z:
        h=next(r[4] for r in map(json.loads,z.open('part-0.jsonl')) if r[9]==23)
    digests=[h,transfer[2]]
    assert h!=transfer[2] and transfer[2]==transfer[3]
    results=[];pairs=[]
    for system in SYSTEMS:
        a=next(a for a in m['artifacts'] if a['name']=='complete-'+system)
        f=DIR/(a['name']+'.zip')
        assert f.stat().st_size==a['size_in_bytes'] and 'sha256:'+sha256(f.read_bytes()).hexdigest()==a['digest']
        wf=a['workflow_run']
        assert (wf['head_sha'],wf['id'],wf['head_branch'])==(PIN_I,RUN_I,'perf/veribiota-060-isolated')
        assert wf['repository_id']==wf['head_repository_id']==1093945460
        j=next(j for j in m['jobs'] if j['name']==f'build ({system})')
        assert j['conclusion']=='success'
        log='\n'.join(j['lines'])
        for part in ('FROZEN '+FROZEN,'CANDIDATE '+CANDIDATE,'STUDY060 '+RUNTIME+' '+TAPE,
                     'READY060 '+MOD, 'ORACLE checked=131072',ORACLE,f'test result: ok. {TESTS_D} passed; 0 failed',
                     'ISOLATED060 2340 '+h,'ISOLATED060 3094 '+transfer[2]):
            assert part in log,part
        assert log.count('test result: ok. 1 passed; 0 failed')==2
        rows,paired=decode(f,system,digests)
        results.extend(rows)
        pairs.extend(paired)
    assert len(results)==4 and len(pairs)==2048
    out('isolated',results);out('isolated_blocks',pairs)
    print('Verified 8,192 completed-history measurements and both control builds.')
    return dict(isolated=results,isoRun=RUN_I,isoPin=PIN_I)
