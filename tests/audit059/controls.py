"""Verify log identity and the additional within-guest order check."""
from pathlib import Path
from hashlib import sha256
from zipfile import ZipFile
import csv,json
from itertools import chain
import diagnostics as diag
from replay import RUNS, CONTROL_RUN, PIN, FROZEN, CANDIDATE, TESTS, ORACLE

ROOT=Path(__file__).resolve().parent
ORDER_RUN=52037940033
ORDER_COMMIT='80d7626d70555892ee7b0070950f76b4f76a7368'
MAIN_SHA='9d3e1ac8ffcf0883827e7993aeb6374f4427ff761b979cff04f5f20daf8b7879'
ORDER_SHA='58bfba82beadf6eddd08387bfc487212afa38fe9c44a6a9694d120d708178a97'
LEAD_SHA='c4961eae58daf320e140eab5ca0012ab4e659527a2de0647788da061b7c11c41'
CROSS=((8,0),(9,0),(9,1),(8,1))

def ordered():
    return [(w,j,(i+k)%2) for i,(w,j) in enumerate(CROSS) for k in (0,1)]

def enforce():
    assert sha256((ROOT/'leads.json').read_bytes().replace(b'\r\n',b'\n')).hexdigest()==LEAD_SHA
    ids=set()
    for i,rid in enumerate([*RUNS,CONTROL_RUN,ORDER_RUN]):
        part=['wave0','wave1','fixed','crossover'][i]
        p=ROOT/part/'provenance.json' if i<2 else ROOT/(part+'.json')
        m=json.loads(p.read_bytes())
        sha=ORDER_COMMIT if i==3 else PIN
        module=ORDER_SHA if i==3 else MAIN_SHA
        branch='perf/veribiota-059-order' if i==3 else 'perf/veribiota-059'
        assert (m['commit'],m['run'])==(sha,rid)
        for a in m['artifacts']:
            assert a['id'] not in ids
            ids.add(a['id'])
            if i>=2:
                assert len(m['artifacts'])==1 and a['name']==part
                wf=a['workflow_run']
                assert (wf['head_sha'],wf['id'],wf['head_branch'])==(sha,rid,branch)
                assert wf['repository_id']==wf['head_repository_id']==1093945460
                raw=(ROOT/(part+'.zip')).read_bytes()
                assert a['size_in_bytes']==len(raw) and a['digest']=='sha256:'+sha256(raw).hexdigest()
        builds=[j for j in m['jobs'] if j['name'].startswith('build') or j['name']=='fixed']
        assert len(builds)==(2 if i<2 else 1)
        for j in builds:
            s='\n'.join(j['lines'])
            assert j['conclusion']=='success'
            for needle in [f'FROZEN {FROZEN}',f'CANDIDATE {CANDIDATE}',f'SCHEDULE059 {module} {LEAD_SHA}',
                            f'test result: ok. {TESTS} passed; 0 failed','ORACLE checked=131072',ORACLE]:
                assert needle in s, needle
        if i<2:continue
        assert len(m['jobs'])==1 and j['name']=='fixed'
        key='FIXED059 ' if i==2 else 'ORDER059 '
        expected=([(w,j) for j in range(10) for w in ((8,9) if j%2==0 else (9,8))] if i==2 else ordered())
        actual=[tuple(map(int,l.split(key)[1].split())) for l in j['lines'] if key in l]
        assert actual==expected
        assert s.count('PROBE059 ')==8*len(expected)
        assert s.count('test result: ok. 1 passed; 0 failed')==len(expected)+1
    assert len(ids)==62
    print("Checked four run IDs, six build logs, 62 unique archives and both repeat sequences.",flush=True)

def crossover():
    leads=json.loads((ROOT/'leads.json').read_bytes())
    data={}
    machines=set()
    with ZipFile(ROOT/'crossover.zip') as z:
        assert sorted(z.namelist())==sorted(f'order-{w}-{j}-{rev}.jsonl' for w,j,rev in ordered())
        for w,j in CROSS:
            signatures,_=diag.primary(w,j)
            for rev in range(2):
                lines=z.read(f'order-{w}-{j}-{rev}.jsonl').splitlines()
                # Reorder complete blocks to the decoder's canonical order. Validate the
                # original record count, workload, actual placement and every other field.
                canonical=[]
                for slot in range(4):
                    c=diag.CASES[(slot+j+3*w)%4]
                    width=1+int(diag.prod(signatures[c][0])*signatures[c][1]<=16384)
                    size=32*8//width
                    blocks=[]
                    for k in range(2):
                        block,lines=lines[:size],lines[size:]
                        assert len(block)==size
                        first=json.loads(block[0])
                        assert first[2]==c and first[18]==(k+j+w+slot+rev)%2
                        blocks.append(block)
                    canonical.extend(chain.from_iterable(blocks[::-1] if rev else blocks))
                assert not lines
                topology,samples=diag.decode(iter(canonical),w,j,signatures,leads)
                machines.add(topology)
                for (place,c,mode),calls in samples.items():
                    first=(diag.CASES.index(c)+rev)%2
                    data[w,j,first,place,c,mode]=calls
    assert len(machines)==1 and len(data)==512
    rows=[]
    for c in ('all',*diag.CASES):
        cases=diag.CASES if c=='all' else (c,)
        for mode in diag.ARMS:
            row=dict(case=c,mode=mode,n=len(cases)*128)
            for first,prefix in enumerate(('split_first','sibling_first')):
                pair=[[[x for case in cases for x in data[w,j,first,place,case,mode]] for w,j in CROSS] for place in diag.PLACES]
                x=diag.contrast(*pair,())
                assert x['n']==row['n']
                row[prefix+'_total']=x['total_delta']
                row[prefix+'_rate']=x['rate_delta']
                row[prefix+'_production']=x['production_delta']
                row[prefix+'_cycles']=x['cycles_delta']
            rows.append(row)
    with (ROOT/'crossover.csv').open('w',encoding='utf-8',newline='') as f:
        w=csv.DictWriter(f,fieldnames=rows[0]);w.writeheader();w.writerows(rows)
    print('Verified 16,384 additional targets and 32,768 bracketing solver calls on the order-check VM.')
    return rows

if __name__=='__main__':
    enforce()
    crossover()
