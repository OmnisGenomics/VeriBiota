"""Reconstruct the 060 CPU windows and bracketing study. No qualification inputs."""
from collections import defaultdict, Counter, namedtuple
from hashlib import sha256
from math import prod
from pathlib import Path
from statistics import median
from random import Random
from zipfile import ZipFile
import json
from replay import CANDIDATE, FROZEN, ORACLE, SYSTEMS, q, out, topology, rowcheck
from independent import Policy, FROZEN as FIXTURES
if not __debug__: raise RuntimeError("Enable assertions")
ROOT=Path(__file__).resolve().parent
DIAG=ROOT/'diag'
PIN_D='adf6d3a557cebf256280b9b48625e22250a8e366'
RUN_D=52041332401
CODE='fd39ef2e8d842f2409aee8640a0928c5b042e7abbd444d4bacdc487bbce6fa6a'
TAPE='98fd0fd61a5c3fe7e457a3fa8a899e745a6f650cb73b79ebd366a1f9f72f4a52'
TESTS_D=127
ARMS=['Wide','Fused','Delay','Combined']
SCENARIOS=['23','Transfer']
Obs=namedtuple('Obs','total production finish span late before by_worker late_both duration receipt work')
def verify_meta():
    m=json.loads((DIAG/'provenance.json').read_bytes())
    assert m['run']==RUN_D and m['commit']==PIN_D
    names={f'study-{o}-{w}-{j}' for o in SYSTEMS for w in (10,11) for j in range(5)}
    assert names=={p.stem for p in DIAG.glob('*.zip')}
    assert len(m['artifacts'])==20 and len(m['jobs'])==22
    for a in m['artifacts']:
        wf=a['workflow_run']
        assert (wf['head_sha'],wf['id'],wf['head_branch'])==(PIN_D,RUN_D,'perf/veribiota-060-study')
        assert wf['repository_id']==wf['head_repository_id']==1093945460
        names.remove(a['name'])
        buf=(DIAG/(a['name']+'.zip')).read_bytes()
        assert len(buf)==a['size_in_bytes'] and a['digest']=='sha256:'+sha256(buf).hexdigest()
    sources=[m]+[json.loads((ROOT/p/'provenance.json').read_bytes()) for p in ['wave0','wave1']]
    assert len({a['id'] for s in sources for a in s['artifacts']})==60
    assert len({a['id'] for s in sources for a in s['jobs']})==66
    jobs={j['name']:j for j in m['jobs']}
    records={}
    for o in SYSTEMS:
        build=jobs.pop(f'build ({o})')
        lines='\n'.join(build['lines'])
        assert build['conclusion']=='success'
        for part in ('FROZEN '+FROZEN,'CANDIDATE '+CANDIDATE,'STUDY060 '+CODE+' '+TAPE,
                     f'test result: ok. {TESTS_D} passed; 0 failed','ORACLE checked=131072',ORACLE,
                     'test result: ok. 1 passed; 0 failed'):
            assert part in lines,part
        for w in (10,11):
            for j in range(5):
                item=jobs.pop(f'measure ({o}, {w}, {j})')
                assert item['conclusion']=='success'
                assert 'test result: ok. 1 passed; 0 failed' in '\n'.join(item['lines'])
                records[o,w,j]=[t.partition('VB060 ')[2].split() for t in item['lines'] if 'VB060 ' in t]
                assert len(records[o,w,j])==30
    assert not names and not jobs
    return records

def analyze(b,r,a):
    ref=b[0]+a[0]
    full=r[0]
    production=full-r[1]
    finish=max(production,min(r[5]+r[8],full))
    def rel(x):return 100*(2*x-ref)/ref
    def late(x):return int(20*x>=11*ref)
    return Obs(rel(full),rel(production),rel(finish),rel(r[8]),late(full),late(production),
               late(finish),int(10*full>=11*max(b[0],a[0])),r[8],max(0,r[5]-r[10]),r[9])

def target(r,a,n):
    rowcheck(r,n,True,False)
    assert (r[12],r[21])==(a&2,64*(a&1))
    assert all(not v for v in r[14:21]+r[22:])
    assert r[9]<=r[6] and r[10]<=r[0]-r[1]

def read(o,w,j,signatures,logs=None):
    with ZipFile(DIAG/f'study-{o}-{w}-{j}.zip') as z:
        name=f'study-{j}.jsonl'
        assert sorted(z.namelist())==['oracle.json',name] and json.loads(z.read('oracle.json'))['sha256']==ORACLE
        lines=iter(map(json.loads,z.read(name).splitlines()))
    kind,wave,shard,host,*affinity=next(lines)
    assert (kind,wave,shard)==('host',w,j) and host in ('avx2','avx512')
    topology(*affinity)
    blocks={2:Counter(),4:Counter()}
    detail=[]
    obs=defaultdict(list)
    audit=Counter()
    for slot in range(30):
        kind,s,c,shape,f,dig,replay=next(lines)
        assert kind=='case' and s==slot
        n=prod(shape)*f
        if logs is not None:
            assert logs[slot]==list(map(str,[w,j,slot,c,prod(shape),f,host,dig]))
        extra=slot>=28 and (slot+w+j)%2==1
        assert c==((slot+j+11*w)%28 if slot<28 else 23)
        if extra:assert (shape,f)==([14,13,17],1)
        idx=28 if extra else c
        sig=[shape,f,dig,replay]
        assert signatures.setdefault(idx,sig)==sig
        if slot<28:
            modes=[2,4,4,2] if (j+w+c)%2==0 else [4,2,2,4]
            policies={m:Policy(m,n) for m in (2,4)}
            seen=Counter()
            for order,m in enumerate(modes):
                kind,num,k,mode,outer,rows=next(lines)
                assert (kind,num,k,mode,len(rows))==('block',c,order,m,48)
                for r in rows:
                    policies[m].check(r,seen[m])
                    seen[m]+=1
                inner=sum(r[2] for r in rows)
                assert 0<=inner<=outer
                zero=sum(r[2]==0 for r in rows)
                counts=dict(outer_ns=outer,inner_ns=inner,outer_zero=int(outer==0),inner_zero=zero,blocks=1,calls=len(rows))
                blocks[m].update(counts)
                detail.append(dict(case=c,position=k+1,mode='Immediate' if m==2 else 'Wide',**counts))
            assert seen=={2:96,4:96}
        else:
            scenario=SCENARIOS[extra]
            for arm in range(4):
                key,a,row,bad=next(lines)
                assert (key,a,bad)==('audit',arm,99)
                target(row,arm,n)
                audit.update(rejected=bad,exact=row[7])
            for cycle in range(128):
                orders=[]
                for _ in range(4):
                    order=[]
                    for position in range(4):
                        kind,k,arm,b,r,a=next(lines)
                        assert (kind,k)==('target',cycle) and 0<=arm<4
                        order.append(arm)
                        for baseline in (b,a): rowcheck(baseline,n,False,False)
                        target(r,arm,n)
                        obs[scenario,arm].append(analyze(b,r,a))
                        audit.update(targets=1,refs=2,fused_stages=r[21])
                    assert len(set(order))==4
                    orders.append(order)
                assert all(len(set(col))==4 for col in zip(*orders))
                assert len({pair for v in orders for pair in zip(v,v[1:])})==12
    assert next(lines,None) is None
    assert len(obs)==8 and all(len(v)==512 for v in obs.values())
    assert all(x['blocks']==56 and x['calls']==2688 for x in blocks.values())
    audit['block_calls']=5376
    assert audit['fused_stages']==2048*64
    return blocks,obs,audit,detail

def summarize(v):
    n=len(v)
    late=sum(x.late for x in v)
    before=sum(x.before for x in v)
    by_w=sum(x.by_worker for x in v)
    return dict(n=n,median=median(x.total for x in v),p95=q(x.total for x in v),late=late,
                production=before,worker=by_w-before,handoff=late-by_w,worker_us=median(x.duration for x in v)/1000,
                late_both=sum(x.late_both for x in v))
def more(v):
    return dict(production_p95=q(x.production for x in v),worker_end_p95=q(x.finish for x in v),
        worker_span_p95=q(x.span for x in v),receipt_p95_us=q(x.receipt for x in v)/1000,
        work_median=median(x.work for x in v),producer_med=median(x.production for x in v))
def savings(x,base):
    return {k+'_save':100*(base[k+'_ns']-x[k+'_ns'])/base[k+'_ns'] for k in ('outer','inner')}

def main():
    logs=verify_meta()
    tables={k:[] for k in ('blocks','block_jobs','block_detail','focus','focus_jobs','contrasts','diag_audits')}
    signatures={}
    rng=Random(60600)
    total=Counter()
    for wave in [10,11]:
        for os in SYSTEMS:
            panel=('Linux ' if os==SYSTEMS[0] else 'Windows ')+'AB'[wave-10]
            runs=[read(os,wave,j,signatures,logs[os,wave,j]) for j in range(5)]
            for j,(blocks,obs,audit,detail) in enumerate(runs):
                for row in detail:tables['block_detail'].append(dict(panel=panel,job=j,**row))
                total.update(audit)
                tables['diag_audits'].append(dict(panel=panel,job=j,**audit))
                for m,name in [(2,'Immediate'),(4,'Wide')]:
                    tables['block_jobs'].append(dict(panel=panel,mode=name,job=j,**blocks[m],**savings(blocks[m],blocks[2])))
            g={m:sum((x[0][m] for x in runs),Counter()) for m in [2,4]}
            for m,name in [(2,'Immediate'),(4,'Wide')]:
                totals={k:g[m][k] for k in ('outer_ns','inner_ns','outer_zero','inner_zero','blocks','calls')}
                tables['blocks'].append(dict(panel=panel,mode=name,**totals,**savings(g[m],g[2])))
            print('BLOCK',tables['blocks'][-1],flush=True)
            draws=[[rng.randrange(5) for _ in range(5)] for _ in range(4000)]
            for sc in SCENARIOS:
                for arm,name in enumerate(ARMS):
                    key=dict(panel=panel,scenario=sc,arm=name)
                    jobs=[run[1][sc,arm] for run in runs]
                    for j,v in enumerate(jobs):
                        tables['focus_jobs'].append(dict(**key,job=j,**summarize(v),**more(v)))
                    allv=[item for job in jobs for item in job]
                    summary=summarize(allv)
                    tables['focus'].append(dict(**key,**summary))
                    if arm==0:
                        wide=summary
                        base=[sum(x.late for x in job) for job in jobs]
                    else:
                        diffs=[sum(x.late for x in job)-base[j] for j,job in enumerate(jobs)]
                        dist=sorted(100*sum(diffs[k] for k in draw)/len(allv) for draw in draws)
                        tables['contrasts'].append(dict(**key,delta=100*sum(diffs)/len(allv),low=dist[99],high=dist[3899],
                            p95_delta=summary['p95']-wide['p95'],job_wins=sum(v<0 for v in diffs)))
    assert len(signatures)==29
    assert sha256(json.dumps([signatures[i] for i in range(28)],separators=(',',':')).encode()).hexdigest()==FIXTURES
    assert total['targets']==81920 and total['refs']==163840 and total['rejected']==15840
    assert total['block_calls']==107520 and total['fused_stages']==2621440
    for name,rows in tables.items():out(name,rows)
    obj={k:tables[k] for k in ('blocks','focus','contrasts')}
    obj.update(diagRun=RUN_D,diagPin=PIN_D,diagTests=TESTS_D,diagTotals=total,transfer=signatures[28])
    (ROOT/'diagnostics.json').write_text(json.dumps(obj,separators=(',',':'),allow_nan=False)+'\n',encoding='utf8')
    print('DIAGNOSTIC',dict(total),flush=True)
if __name__=='__main__':main()
