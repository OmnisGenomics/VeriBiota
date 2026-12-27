"""Validate VERIBIOTA-061 measurements and score the runtime061 primary trial.

Run offline with Python 3.11+ beside wave0 and wave1. All 40 jobs count.
Fused (index 5) is the preselected policy. No diagnostic enters these scores.
"""
from collections import Counter, defaultdict
import csv
from fractions import Fraction
from hashlib import sha256
import json
from math import prod
from pathlib import Path
from statistics import median
from zipfile import ZipFile

if not __debug__:
    raise RuntimeError("Enable assertions")

ROOT = Path(__file__).resolve().parent
PIN = '2da9c3cbd185210a2fd4ab7ee0be7f449c021d1f'
RUNS = [52044042328,52044042354]
ENGINE = 'f04dd246600e915818e4da2dbd9f487a9dadf84a1c4bd16e788673f448505b7e'
TAPE = 'a149bb81bd1a41763522f97e53921eba3958f995aa7a7d7345124fccb965d07b'
PRIMARY = 5
TESTS = 131
FROZEN = '552d3852dca985d1407eb7704927dab566d06ad4'
CANDIDATE = '79ed53154526eaf5d4a8d3050254378ed1104dab5f2ef0be99f698acd5f87354'
ORACLE = 'eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6'
MODES = 'Solver Duplicate Immediate Spin Wide Fused Both FusedBoth'.split()
SYSTEMS = ('ubuntu-24.04','windows-2022')
JOBS = range(10)
CASES = range(28)


def out(name, rows):
    with (ROOT / (name+'.csv')).open('w', newline='', encoding='utf8') as f:
        w = csv.DictWriter(f, fieldnames=rows[0])
        w.writeheader()
        w.writerows(rows)


def q(values, p=95):
    a = sorted(values)
    i,k = divmod((len(a)-1)*p,100)
    return (a[i]*(100-k)+a[min(i+1,len(a)-1)]*k)/100


def ratio(t, b):
    return 100*(t-b)/b


def gate(rows):
    # Compare with strict limits using the unrounded rational interpolants.
    a = [Fraction(100*(t-b),b) for t,b in rows]
    m,z = median(a),q(a)
    return float(m),float(z),int(m<5 and z<10)


def schedule(seed, cycles):
    def shuffle():
        nonlocal seed
        a = list(range(8))
        for i in range(7,0,-1):
            seed = (6364136223846793005*seed+1) % (1<<64)
            j = (seed>>32)%(i+1)
            a[i],a[j] = a[j],a[i]
        return a
    for c in range(cycles):
        a = shuffle()
        for offset in shuffle():
            yield c,[a[(i+offset)%8] for i in (0,1,7,2,6,3,5,4)]


def topology(mask, core, producer, worker):
    assert producer==(mask & -mask) and (producer&core)==producer and mask&core==core
    assert mask&~core and worker==1<<((mask&~core).bit_length()-1)


def rowcheck(r, values, active, ready):
    assert len(r)==25 and all(type(v)==int and v>=0 for v in r)
    assert r[0]>r[1] and r[3]==0 and r[13]==int(active)
    assert r[7]==(33*values if active else 0)
    parts = 1 if values<=32768 else 2 if values<=65536 else 4
    assert r[4]==(33*parts if active else 0)
    assert r[11]==((r[12]+1)*parts if r[12] else 0)
    assert r[10]<=r[5]+200 and r[5]+r[8]<=r[0]+200
    if ready is None:
        # Instrumented parking repeats record cumulative and worst wake lag.
        assert values>32768 and r[18]>=r[19]
    else:
        assert (1<=r[18]<=1025) if ready else r[18]==0


def read_meta(w, identities):
    folder = ROOT / ('wave'+str(w))
    m = json.loads((folder/'provenance.json').read_text(encoding='utf8'))
    assert (m['run'],m['commit'],m['wave'])==(RUNS[w],PIN,w+12)
    expected = {f'results-{system}-{j}' for system in SYSTEMS for j in JOBS}
    for a in m['artifacts']:
        name = a['name']
        expected.remove(name)
        assert a['id'] not in identities
        identities.add(a['id'])
        wf = a['workflow_run']
        assert wf['head_sha']==PIN and wf['id']==m['run'] and wf['head_branch']=='perf/veribiota-061'
        assert wf['repository_id']==wf['head_repository_id']==1093945460
        raw = (folder/(name+'.zip')).read_bytes()
        assert len(raw)==a['size_in_bytes'] and 'sha256:'+sha256(raw).hexdigest()==a['digest']
    assert not expected and len(m['jobs'])==22
    assert {a.name for a in folder.glob('results-*.zip')}=={
        f'results-{system}-{j}.zip' for system in SYSTEMS for j in JOBS}
    names = {f'build ({system})' for system in SYSTEMS}
    names.update(f'measure ({system}, {i})' for system in SYSTEMS for i in JOBS)
    assert {j['name'] for j in m['jobs']}==names
    assert len({j['id'] for j in m['jobs']})==22
    records = {}
    for j in m['jobs']:
        assert j['conclusion']=='success'
        s = '\n'.join(j['lines'])
        if j['name'].startswith('build'):
            assert f'FROZEN {FROZEN}' in s and f'CANDIDATE {CANDIDATE}' in s
            assert f'ENGINE061 {ENGINE} {TAPE}' in s
            assert f'test result: ok. {TESTS} passed; 0 failed' in s
            assert 'ORACLE checked=131072' in s and ORACLE in s
            assert 'test result: ok. 1 passed; 0 failed' in s
        else:
            assert s.count('VB061 ')==28 and 'test result: ok. 1 passed' in s
            records[j['name']] = [t.partition('VB061 ')[2].split() for t in j['lines'] if 'VB061 ' in t]
    return folder,records


def primary_panel(w, system, folder, records, signatures, panels, cells, audits, byjob, positions, hits):
    wave = w+12
    panel = ('Linux ' if system.startswith('ubuntu') else 'Windows ')+'AB'[w]
    groups = defaultdict(list)
    cpu = defaultdict(Counter)
    counts = defaultdict(Counter)
    for j in JOBS:
        with ZipFile(folder/f'results-{system}-{j}.zip') as z:
            expected=['oracle.json',f'part-{j}.jsonl']
            if system=='windows-2022':
                expected.append(f'probe-{j}.jsonl')
            assert sorted(z.namelist())==expected
            assert json.loads(z.read('oracle.json'))['sha256']==ORACLE
            lines = z.read(f'part-{j}.jsonl').splitlines()
        assert len(lines)==2688
        arch = set()
        for slot in CASES:
            c = (slot+j+11*wave)%28
            paths = [set() for _ in MODES]
            for i,line in enumerate(lines[96*slot:96*(slot+1)]):
                r = json.loads(line)
                assert len(r)==22 and (r[0],r[9],r[11],r[12],r[18],r[19])==(j,c,0,wave,i,[0,0])
                sig = (r[1],r[2],r[4],r[10])
                assert signatures.setdefault(c,sig)==sig
                topology(r[8],*r[13:16])
                arch.add((r[3],r[8],*r[13:16]))
                if i==0:
                    f,sites = r[2],prod(r[1])
                    values = sites*f
                    # Each of 32 time steps has two stages. The worker
                    # evaluates each rate on an entire volume for small
                    # fields, or once per z plane for larger fields.
                    units = 1 if values<=4096 else r[1][0]
                    per_run = 2*32*units*(2 if c in (4,5,6) else 1)
                    small = values<=16384
                    assert records[f'measure ({system}, {j})'][slot]==[str(j),str(sites),str(f),r[3],r[4]]
                    seq = schedule(55001+wave*99991+j*101+sites+f,6 if small else 12)
                    exact,fail = r[16:18]
                    assert len(exact)==len(fail)==8 and exact[:2]==fail[:2]==[0,0]
                if not small or i%2==0:
                    cy,order = next(seq)
                assert r[5]==cy and r[6]==order and r[16:18]==[exact,fail] and len(r[7])==8
                for k,a in enumerate(r[7]):
                    ready = small and k in (6,7) and i%2==1
                    rowcheck(a,values,k>=2,ready)
                    assert a[22]==0 and a[23]==(per_run if k in (5,7) else 0)
                    if k==PRIMARY:
                        hits[c].update(calls=1,hits=a[23])
                    paths[k].add((a[12],a[15],ready))
                    cpu[k][j] += a[2]
                    production = a[0]-a[1]
                    finished = min(a[0],max(production,a[5]+a[8]))
                    groups[k,c].append((j,i,r[7][0][0],a[0],production,finished,r[7][1][0]))
            assert next(seq,None) is None
            for k in range(2,8):
                assert exact[k]==33*values*len({(a,b) for a,_,b in paths[k]})
                assert fail[k]==11*f*len(paths[k])
                counts[k].update(valid=96,rejected=fail[k],bitwise=exact[k])
        assert len(arch)==1 and next(iter(arch))[0] in ('avx2','avx512')
    assert all(cpu[2][j]>0 for j in JOBS)
    for k,name in enumerate(MODES):
        scores = []
        for c in CASES:
            g = groups[k,c]
            assert len(g)==960
            m,p,passed = gate([(t,b) for j,i,b,t,d,f,h in g])
            late = sum(10*t>=11*b for j,i,b,t,d,f,h in g)
            prod_late = sum(10*d>=11*b for j,i,b,t,d,f,h in g)
            worker_late = sum(10*d<11*b<=10*f for j,i,b,t,d,f,h in g)
            s = dict(panel=panel,case=c,mode=name,n=len(g),median=m,p95=p,passed=passed,late=late,production=prod_late,
                worker=worker_late,handoff=late-prod_late-worker_late,late_vs_both=sum(10*t>=11*max(b,h) for j,i,b,t,d,f,h in g),
                no_handoff_p95=q(ratio(f,b) for j,i,b,t,d,f,h in g),producer_p95=q(ratio(d,b) for j,i,b,t,d,f,h in g))
            cells.append(s)
            scores.append(s)
            if k in (PRIMARY,4):
                for j in JOBS:
                    byjob.append(dict(panel=panel,mode=name,case=c,job=j,late=sum(10*x[3]>=11*x[2] for x in g if x[0]==j),
                        omit_p95=q(ratio(x[3],x[2]) for x in g if x[0]!=j)))
                sig = signatures[c]
                if prod(sig[0])*sig[1]<=16384:
                    for pos in [0,1]:
                        sub = [(x[3],x[2]) for x in g if x[1]%2==pos]
                        med,z,_ = gate(sub)
                        positions.append(dict(panel=panel,mode=name,case=c,position=pos+1,median=med,p95=z,late=sum(10*t>=11*b for t,b in sub)))
        used,reference = sum(cpu[k].values()),sum(cpu[2].values())
        missed = [s['case'] for s in scores if not s['passed']]
        summary = dict(panel=panel,mode=name,passed=28-len(missed),miss=' '.join(map(str,missed)),
            median=max(s['median'] for s in scores),p95=max(s['p95'] for s in scores),saving=100*(reference-used)/reference,
            cpu_ns=used,immediate_ns=reference,cpu_pass=int(100*used<=78*reference),jobs=sum(100*cpu[k][j]<=78*cpu[2][j] for j in JOBS))
        panels.append(summary)
        if k>=2:
            audits.append(dict(panel=panel,mode=name,**counts[k]))
        if k==PRIMARY:
            print('PRIMARY',summary,flush=True)


def main():
    assert MODES[PRIMARY]=='Fused' and len(set(RUNS))==2
    assert len(PIN)==40 and len(ENGINE)==len(TAPE)==64 and min(RUNS)>0
    identities,signatures = set(),{}
    hits=defaultdict(Counter)
    panels,cells,audits,byjob,positions = [],[],[],[],[]
    for w in (0,1):
        folder,records = read_meta(w, identities)
        for system in SYSTEMS:
            primary_panel(w,system,folder,records,signatures,panels,cells,audits,byjob,positions,hits)
    assert len(identities)==40 and len(signatures)==28 and len(cells)==896
    assert len(panels)==32 and len(byjob)==2240 and len(positions)==96 and len(audits)==24
    assert signatures[0]==signatures[8] and signatures[7]==signatures[9]
    totals = {k:sum(t[k] for t in audits) for k in ['valid','rejected','bitwise']}
    print('AUDITS',totals,flush=True)
    assert totals['valid']==645120 and totals['rejected']>0 and totals['bitwise']>0
    shapes,fusion = [],[]
    for c in CASES:
        shape,fields,_,_ = signatures[c]
        values = prod(shape)*fields
        calls,observed=hits[c]['calls'],hits[c]['hits']
        rates=2 if c in (4,5,6) else 1
        # Report actual counter readings, after checking each raw row above.
        assert calls==3840
        per_run,rem=divmod(observed,calls)
        fused,tail=divmod(per_run,64*(1 if values<=4096 else shape[0]))
        assert rem==tail==0 and fused==rates
        fusion.append(dict(case=c,rates=rates,fused_rates=fused,per_run=per_run,
                           calls=calls,hits=observed,covered=int(fused>0)))
        shapes.append(dict(case=c,shape=' × '.join(map(str,shape)),fields=fields,values=values,
            units=33*(1 if values<=32768 else 2 if values<=65536 else 4),
            repeated=next((i for i in CASES if i!=c and signatures[i]==signatures[c]),None)))
    for name,rows in [('panels',panels),('workloads',cells),('jobs',byjob),('positions',positions),('audits',audits),('shapes',shapes),('fusion',fusion)]:
        out(name,rows)
    obj = dict(panels=panels,cells=cells,positions=positions,byjob=byjob,shapes=shapes,fusion=fusion,modes=MODES,
               totals=totals,runs=RUNS,commit=PIN,primary=MODES[PRIMARY],audits=audits)
    (ROOT/'primary.json').write_text(json.dumps(obj,separators=(',',':'),allow_nan=False)+'\n',encoding='utf8', newline='\n')
    print('FUSION',sum(r['covered'] for r in fusion),'workloads,',
          sum(r['hits'] for r in fusion),'primary fused calls in',totals['valid']//6,'histories')
    print('Validated 896 primary cells, 32 panel summaries and 24 audit rows.')


if __name__ == '__main__':
    main()
