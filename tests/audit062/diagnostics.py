"""Score the supplemental 062 trials, preserving the original process accounting."""
from collections import Counter, defaultdict
from fractions import Fraction
from hashlib import sha256
from math import prod
from statistics import median
from zipfile import ZipFile
import json

from independent import Policy
from fixtures import manifest
from replay import (ROOT, MODES, ENGINE, TAPE, FROZEN, CANDIDATE, ORACLE, SYSTEMS, JOBS,
                    out, q, topology, schedule)

STUDY = '054e2f81339e794376ca4b01a224a25d4ad568e0'
RUN = 52048611659
BRANCH = 'perf/veribiota-062-duty'
HARNESS = '26305213f5a2a84a95bd7325690881b193d12fea70d79a4ad7da5cdd2d06b62c'
CONDITIONS = ('Quiet','Worker','Producer')
SHAPES = {m['case']:m for m in manifest()}
for d in SHAPES.values():
    d['values'] = prod(d['shape'])*d['fields']
    d['per_run'] = 64*d['fused_rates']*(1 if d['values']<=4096 else d['shape'][0])
assert [d['per_run'] for d in SHAPES.values()]==[64,1664,1024,1088,2432,2944,1152,0]
SUPP = ROOT/'study'


def provenance():
    meta=json.loads((SUPP/'provenance.json').read_bytes())
    assert (meta['run'],meta['wave'],meta['commit'])==(RUN,17,STUDY)
    expected={f'results-{os}-{j}' for os in SYSTEMS for j in JOBS}
    assert {p.stem for p in SUPP.glob('*.zip')}==expected
    assert len({a['id'] for a in meta['artifacts']})==20
    for a in meta['artifacts']:
        expected.remove(a['name'])
        r=a['workflow_run']
        assert r['head_sha']==STUDY and r['head_branch']==BRANCH and r['id']==RUN
        assert r['repository_id']==r['head_repository_id']==1093945460
        data=(SUPP/(a['name']+'.zip')).read_bytes()
        assert len(data)==a['size_in_bytes'] and 'sha256:'+sha256(data).hexdigest()==a['digest']
    assert not expected
    expected={f'build ({s})' for s in SYSTEMS}|{f'measure ({s}, {j})' for s in SYSTEMS for j in JOBS}
    logs={}
    assert len({j['id'] for j in meta['jobs']})==22
    for job in meta['jobs']:
        name=job['name']
        expected.remove(name)
        assert job['conclusion']=='success'
        lines=job['lines']
        s='\n'.join(lines)
        if name.startswith('build'):
            assert f'FROZEN {FROZEN}' in s and f'CANDIDATE {CANDIDATE}' in s
            assert f'ENGINE061 {ENGINE} {TAPE}' in s and f'STUDY062 {HARNESS}' in s
            assert 'test result: ok. 132 passed; 0 failed' in s
            assert 'ORACLE checked=131072' in s and ORACLE in s
            assert 'test result: ok. 1 passed; 0 failed' in s
        else:
            assert s.count('test result: ok. 1 passed; 0 failed')==2
            logs[name]=[[v.partition(mark)[2].split() for v in lines if mark in v]
                        for mark in ('EXTRA062 ','SOAK062 ')]
            assert list(map(len,logs[name]))==[8,6]
    assert not expected
    return logs


def identity(signatures,c,digest,replayed):
    assert all(len(x)==64 and len(bytes.fromhex(x))==32 for x in (digest,replayed))
    assert signatures.setdefault(c,(digest,replayed))==(digest,replayed)


def archived_controls():
    # Match 22/23 to primary qualification by full producer and replay hash.
    refs={}
    with ZipFile(ROOT/'wave0'/'results-ubuntu-24.04-0.zip') as a:
        for line in a.read('part-0.jsonl').splitlines()[::96]:
            r=json.loads(line)
            if r[9] in (22,23):
                identity(refs,r[9],r[4],r[10])
    assert set(refs)=={22,23}
    return refs


def transfer(lines,j,host,log,signatures,data,cost,audits):
    assert len(lines)==8*96
    for slot in range(8):
        c=28+(slot+j+17*11)%8
        spec=SHAPES[c]
        n=spec['values']
        f=spec['fields']
        small=n<=16384
        sched=schedule(55001+17*99991+j*101+prod(spec['shape'])+f,6 if small else 12)
        policies=[Policy(k,n,spec['per_run']) for k in range(8)]
        for i,line in enumerate(lines[96*slot:96*(slot+1)]):
            r=json.loads(line)
            assert len(r)==22 and (r[0],r[9],r[11],r[12],r[18])==(j,c,0,17,i)
            assert r[19:]==[[0,0],None,None] and len(r[7])==8
            assert r[1]==spec['shape'] and r[2]==f and r[3] in ('avx2','avx512')
            assert [r[8],*r[13:16]]==host
            identity(signatures,c,r[4],r[10])
            if i==0:
                assert log[slot]==[str(j),str(c),r[4],r[10]]
                exact,bad=r[16:18]
                assert len(exact)==len(bad)==8 and exact[:2]==bad[:2]==[0,0]
            if not small or i%2==0: cycle,order=next(sched)
            assert r[5:7]==[cycle,order] and r[16:18]==[exact,bad]
            for k,t in enumerate(r[7]):
                policies[k].check(t,i)
                cost['Transfer',c,k][j]+=t[2]
                if k in (4,5):
                    data['Transfer',c,k].append((j,i,t[0],r[7][0][0],t[0]-t[1],t[5]+t[8]))
        assert next(sched,None) is None
        for k in range(2,8):
            assert policies[k].audit(f)==(exact[k],bad[k])
            audits['Transfer',k].update(valid=96,rejected=bad[k],bitwise=exact[k])


def order(j,arm):
    seed=62001+7919*j+379*arm
    def mix(a):
        nonlocal seed
        for k in (3,2,1):
            seed=(seed*6364136223846793005+1) % (1<<64)
            pos=(seed>>32)%(k+1)
            a[k],a[pos]=a[pos],a[k]
        return a
    for cycle in range(16):
        modes=mix([0,2,4,5])
        for off in mix([0,1,2,3]):
            yield [modes[(step+off)%4] for step in [0,1,3,2]]


def soak(records,j,host,log,panel,signatures,data,cost,outer,audits,loads):
    for ix,step in enumerate((0,1,5,2,4,3)):
        arm=(step+5*j)%6
        kind=arm//2
        cond=CONDITIONS[kind]
        c=22+arm%2
        tag,ident,condition,d,r,wall,load,exact,bad=next(records)
        assert (tag,ident,condition)==('case',c,kind)
        assert log[ix]==list(map(str,[j,c,kind,d,wall]))
        identity(signatures,c,d,r)
        n=15*11*21 if c==22 else 13*12*15
        assert exact==[33*n]*3 and bad==[11]*3
        pin,used,elapsed,bursts,work,active_ns=load
        assert wall>0
        if kind:
            assert pin==host[3 if kind==1 else 2]
            assert used>=0 and elapsed>=wall and bursts>0 and work>0 and 5000000*bursts<=active_ns<=elapsed
        else:
            assert load==[0]*6
        loads.append(dict(panel=panel,job=j,case=c,condition=cond,logical_mask=pin,run_ns=wall,
                         competitor_cpu_ns=used,competitor_wall_ns=elapsed,bursts=bursts,
                         load_pct=100*used/elapsed if elapsed else 0,
                         thread_work=work,work_unit='cycles' if panel=='Windows' else 'thread CPU ns',
                         burst_wall_ns=active_ns,burst_wall_pct=100*active_ns/elapsed if elapsed else 0))
        for k,x,y in zip((2,4,5),exact,bad):
            audits[cond,k].update(valid=4096,rejected=y,bitwise=x)
        for i,seq in enumerate(order(j,arm)):
            block={}
            for k in seq:
                b,m,whole,samples=next(records)
                assert (b,m)==(i,k) and len(samples)==64
                total=0
                hits=64 if k==5 else 0
                for pos,t in enumerate(samples):
                    assert len(t)==9 and all(type(x)==int and 0<=x<2**64 for x in t)
                    end,tail,cpu,status,start,values,span,gap,count=t
                    assert end>tail and status==0 and gap<=cpu and (pos%2 or not gap)
                    assert values==(33*n if k else 0) and count==hits
                    assert start+span<=end+200 and (k or start==span==0)
                    total+=cpu
                assert whole>=total
                cost[cond,c,k][j]+=total
                outer[cond,c,k][j]+=whole
                block[k]=samples
            for k in (4,5):
                data[cond,c,k].extend((j,i,t[0],a[0],t[0]-t[1],t[4]+t[6])
                                      for t,a in zip(block[k],block[0],strict=True))
    assert next(records,None) is None


def savings(used,base):
    assert base>0
    return 100*(base-used)/base


def compare_times(g):
    # Calculate both interpolants with exact ratios. No rounding at the limits.
    ratios=sorted(Fraction(100*(t-b),b) for _,_,t,b,_,_ in g)
    center=median(ratios)
    idx,f=divmod(95*(len(ratios)-1),100)
    tail=(ratios[idx]*(100-f)+ratios[idx+1]*f)/100
    late=sum(10*t>=11*b for _,_,t,b,_,_ in g)
    prod_late=sum(10*p>=11*b for _,_,t,b,p,w in g)
    worker=sum(10*p<11*b<=10*min(t,w) for _,_,t,b,p,w in g)
    return dict(n=len(g),median=float(center),p95=float(tail),passed=int(center<5 and tail<10),
                late=late,production=prod_late,worker=worker,handoff=late-prod_late-worker,
                solver_us=median(x[3] for x in g)/1000,solver_p95_us=q(x[3] for x in g)/1000,
                elapsed_us=median(x[2] for x in g)/1000,elapsed_p95_us=q(x[2] for x in g)/1000,
                double_time=sum(t>=2*b for _,_,t,b,p,w in g))


def describe(panel,cond,k,data,cost,outer,loads,jobrows):
    stress=cond!='Transfer'
    ids=(22,23) if stress else tuple(SHAPES)
    common=dict(panel=panel,mode=MODES[k])
    if stress:common['condition']=cond
    cells=[]
    for c in ids:
        g=data[cond,c,k]
        assert len(g)==(40960 if stress else 960)
        current=cost[cond,c,k]
        base=cost[cond,c,2]
        a,b=sum(current.values()),sum(base.values())
        row=dict(**common,case=c,**compare_times(g),cpu_ns=a,immediate_ns=b,saving=savings(a,b))
        if stress:
            row['early_p95']=q(100*(x[2]-x[3])/x[3] for x in g if x[1]<16)
            row['late_p95']=q(100*(x[2]-x[3])/x[3] for x in g if x[1]>=48)
            row['outer_saving']=savings(sum(outer[cond,c,k].values()),sum(outer[cond,c,2].values()))
        cells.append(row)
        for j in JOBS:
            sub=[x for x in g if x[0]==j]
            assert len(sub)*10==len(g)
            jobrows.append(dict(panel=panel,condition=cond,mode=MODES[k],case=c,job=j,n=len(sub),
                late=sum(10*t>=11*ref for _,_,t,ref,_,_ in sub),
                p95=q(100*(t-ref)/ref for _,_,t,ref,_,_ in sub),cpu_ns=current[j],immediate_ns=base[j],
                outer_cpu_ns=outer[cond,c,k][j] if stress else '',
                outer_immediate_ns=outer[cond,c,2][j] if stress else ''))
    misses=[r['case'] for r in cells if not r['passed']]
    totals=lambda key,m: [sum(key[cond,c,m][j] for c in ids) for j in JOBS]
    used=totals(cost,k)
    ref=totals(cost,2)
    assert min(ref)>0
    a,b=sum(used),sum(ref)
    summary=dict(**common,passed=len(ids)-len(misses),miss=' '.join(map(str,misses)),
        median=max(r['median'] for r in cells),p95=max(r['p95'] for r in cells),
        saving=savings(a,b),cpu_pass=int(100*a<=78*b),cpu_ns=a,immediate_ns=b,
        jobs=sum(100*u<=78*v for u,v in zip(used,ref)))
    if stress:
        subset=[r for r in loads if r['condition']==cond and r['panel']==panel]
        assert len(subset)==20
        denom=sum(r['competitor_wall_ns'] for r in subset)
        summary['load_pct']=100*sum(r['competitor_cpu_ns'] for r in subset)/denom if denom else 0
        summary['outer_saving']=savings(sum(totals(outer,k)),sum(totals(outer,2)))
    return summary,cells


def stress_context(score,series):
    """Exploratory only. Keep call position, pair solver blocks within each job."""
    repeated,blocks=[],[]
    wall=reference=0
    assert len(series)==40960
    for offset in range(0,len(series),64):
        chunk=series[offset:offset+64]
        assert all((x[0],x[1])==divmod(offset//64,64) for x in chunk)
        timed=sum(x[2] for x in chunk)
        base=sum(x[3] for x in chunk)
        wall+=timed
        reference+=base
        blocks.append(100*(timed-base)/base)
        for pos,x in enumerate(chunk):
            ref=series[(offset^64)+pos]
            assert ref[0]==x[0] and ref[1]==(x[1]^1)
            repeated.append(100*(x[3]-ref[3])/ref[3])
    assert len(blocks)==640 and len(repeated)==40960
    return dict(panel=score['panel'],condition=score['condition'],case=score['case'],mode=score['mode'],
        pair_p95=score['p95'],solver_repeat_p95=q(repeated),block_p95=q(blocks),
        pooled_wall_pct=100*(wall-reference)/reference,wall_ns=wall,solver_ns=reference)


def analyze(system,logs,signatures,results):
    panel='Windows' if system.startswith('windows') else 'Linux'
    data=defaultdict(list)
    cost,outer,audits=defaultdict(Counter),defaultdict(Counter),defaultdict(Counter)
    for j in JOBS:
        dispatch,stress=logs[f'measure ({system}, {j})']
        with ZipFile(SUPP/f'results-{system}-{j}.zip') as z:
            assert sorted(z.namelist())==[f'extra-{j}.jsonl','oracle.json',f'soak-{j}.jsonl']
            assert json.loads(z.read('oracle.json'))['sha256']==ORACLE
            with z.open(f'soak-{j}.jsonl') as f:
                records=map(json.loads,f)
                tag,job,*host=next(records)
                assert tag=='host' and job==j
                topology(*host)
                transfer(z.read(f'extra-{j}.jsonl').splitlines(),j,host,dispatch,signatures,data,cost,audits)
                soak(records,j,host,stress,panel,signatures,data,cost,outer,audits,results['loads'])
    for (cond,k),values in audits.items():
        results['extra_audits'].append(dict(panel=panel,condition=cond,mode=MODES[k],**values))
    for cond in ('Transfer',*CONDITIONS):
        for k in (4,5):
            score,cells=describe(panel,cond,k,data,cost,outer,results['loads'],results['extra_jobs'])
            results['extra_panels' if cond=='Transfer' else 'stress_panels'].append(score)
            results['extra_cells' if cond=='Transfer' else 'stress'].extend(cells)
            if cond!='Transfer':
                results['stress_context'].extend(stress_context(r,data[cond,r['case'],k]) for r in cells)
            if k==5:print('SUPPLEMENT',score,flush=True)


def main():
    logs=provenance()
    signatures=archived_controls()
    results=defaultdict(list)
    for system in SYSTEMS:analyze(system,logs,signatures,results)
    assert len(signatures)==10
    assert {k:len(v) for k,v in results.items()}==dict(extra_cells=32,extra_panels=4,stress=24,
        stress_panels=12,extra_audits=30,loads=120,extra_jobs=560,stress_context=24)
    for key,rows in results.items():out(key,rows)
    def totals(is_stress):
        a=[x for x in results['extra_audits'] if (x['condition']!='Transfer')==is_stress]
        return {k:sum(r[k] for r in a) for k in ('valid','rejected','bitwise')}
    obj=dict(loads=results['loads'],stressContext=results['stress_context'],extraShapes=list(SHAPES.values()),extraPanels=results['extra_panels'],extraCells=results['extra_cells'],
        stress=results['stress'],stressPanels=results['stress_panels'],extraTotals=totals(False),
        stressTotals=totals(True),studyRun=RUN,studyPin=STUDY)
    assert obj['extraTotals']['valid']==92160 and obj['stressTotals']['valid']==1474560
    (ROOT/'diagnostics.json').write_bytes((json.dumps(obj,separators=(',',':'),allow_nan=False)+'\n').encode())
    print('Extra checks',obj['extraTotals'],obj['stressTotals'],flush=True)


if __name__=='__main__':main()
