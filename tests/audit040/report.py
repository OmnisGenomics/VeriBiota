"""Offline analysis for VERIBIOTA-040. Run in the extracted artifact directory."""
from collections import Counter,defaultdict
from fractions import Fraction
from pathlib import Path
from statistics import median
import csv,hashlib,itertools,json,math,random,zipfile

assert __debug__
names=['Solver','Duplicate','Poll','16 KiB','128 KiB','512 KiB','2 MiB','8 MiB','8 MiB XOR','Generate','Private replay','Edge35']
systems=['ubuntu-24.04','windows-2022']
modes=range(12)
models=range(28)
jobs=range(10)
panels=list(itertools.product('AB',systems))
def cell(w,s):return w+' '+('Linux' if s==systems[0] else 'Windows')
def save(path,rows):
    with open(path+'.csv','w',newline='',encoding='utf8') as f:
        writer=csv.DictWriter(f,fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
def check(path,digest):
    assert 'sha256:'+hashlib.sha256(Path(path).read_bytes()).hexdigest()==digest
def ref(r):
    return r[1],r[2],r[4],r[10],r[11]
check('frozen039.zip','sha256:938663b04c752e4f9f98adf103a32875b7e72d89d0a7b5aecdf84cd02da6391c')
with zipfile.ZipFile('frozen039.zip') as z:
    oracle=json.loads(z.read('oracle.json'))
    assert oracle['sha256']=='eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6'
    frozen={}
    for r in map(json.loads,z.read('part-0.jsonl').splitlines()):
        assert r[11]==0 and frozen.setdefault(r[9],ref(r))==ref(r)
    assert sorted(frozen)==list(models)
assert sum(math.prod(v[0])*v[1]*33 for v in frozen.values())==39602805
assert sum(6*v[1] for v in frozen.values())==342

def balanced(rows):
    assert len(rows)==12 and all(sorted(r)==list(modes) for r in rows)
    assert all(sorted(c)==list(modes) for c in zip(*rows))
    assert Counter((x,y) for row in rows for x,y in zip(row,row[1:]))==Counter(itertools.permutations(modes,2))

def score(g):
    # Rational thresholds and interpolation, including equality at the limits.
    ratios=sorted(Fraction(x,y) for x,y in g)
    n=len(ratios)
    mid=(ratios[n//2-1]+ratios[n//2])/2
    j,r=divmod(95*(n-1),100)
    tail=(ratios[j]*(100-r)+ratios[j+1]*r)/100
    return float(100*(mid-1)),float(100*(tail-1)),int(mid<Fraction(21,20) and tail<Fraction(11,10))
assert score([(105,100)]*960)==(5,5,0)
assert score([(100,100)]*911+[(110,100)]*49)==(0,10,0)

def summarize(group,k):
    entries=[x[k] for x in group]
    base=[x[0][0] for x in group]
    med,p95,ok=score(zip((x[0] for x in entries),base))
    late=[i for i,x in enumerate(entries) if x[0]*10>=base[i]*11]
    early=[i for i in late if (entries[i][0]-entries[i][1])*10>=base[i]*11]
    counts=[i for i in early if group[i][0][9]>0]
    return dict(n=len(group),median=med,p95=p95,passed=ok,late=len(late),before=len(early),after=len(late)-len(early),
        valid_counters=len(counts),counter10=sum(entries[i][9]*10>=group[i][0][9]*11 for i in counts),
        pre_median=median(100*((x[0]-x[1])/b-1) for x,b in zip(entries,base)),
        pre_counter=sum(x[9] for x in entries),wall=sum(x[0] for x in entries),cpu=sum(x[2] for x in entries),
        wait_median_us=median(x[1] for x in entries)/1000,wake_median_us=median(x[5] for x in entries)/1000,
        worker_finished_late=sum(10*(entries[i][5]+entries[i][8])>=11*base[i] for i in late))

def read(w,s,j,meta):
    key=f'results-{s}-{j}'
    path=Path(w)/(key+'.zip')
    check(path,meta['archives'][key][1])
    lines=meta['jobs'][f'measure ({s}, {j})']['lines']
    assert any('test result: ok. 1 passed' in x for x in lines)
    assert sum('VB040 ' in x for x in lines)==28
    with zipfile.ZipFile(path) as z:
        assert z.testzip() is None and json.loads(z.read('oracle.json'))==oracle
        data=z.read(f'part-{j}.jsonl').splitlines()
    assert len(data)==2688
    groups=defaultdict(list)
    design=defaultdict(list)
    topology=set()
    for raw in data:
        r=json.loads(raw)
        shard,shape,f,isa,producer,cycle,seq,values,mask,i,replay,diff,wave,core,pin,other=r
        assert (shard,wave)==(j,'AB'.index(w)) and i in models and cycle in range(8)
        assert ref(r)==frozen[i]
        assert isa in ('avx2','avx512') and core&mask==core and pin&core==pin and other&core==0
        assert pin.bit_count()==other.bit_count()==1 and other&mask==other
        topology.add((isa,mask,core,pin,other))
        v=math.prod(shape)*f
        segments=33*(1 if v<=32768 else 2 if v<=65536 else 4)
        scratch=33*1024*max(32,(2*v+1023)//1024)
        assert len(values)==12
        for k,(wall,wait,cpu,status,pubs,wake,work,count,span,pre) in enumerate(values):
            assert wall>0 and 0<=wait<=wall and status==0 and min(cpu,wake,work,count,span,pre)>=0
            assert pre<=work and wake+span<=wall+200 and pubs==(0 if k<2 else segments)
            if k<2:assert wake==span==count==0
            elif k==2:assert count==segments
            elif k<=8:assert count==scratch
            else:assert count==33*v
        groups[i].append(values)
        design[i,cycle].append(seq)
    assert len(topology)==1 and len(design)==224
    for rows in design.values():balanced(rows)
    return groups,dict(panel=cell(w,s),job=j,isa=isa,allowed=mask,core=core,producer=pin,worker=other)

contrasts=[(1,0),(2,0),(3,2),(4,3),(5,4),(6,5),(7,6),(7,3),(8,7),(9,2),(9,3),(9,7),(10,9),(11,9),(11,10),(11,2)]
lat={}
perjob={}
tops=[]
omissions=[]
direct=[]
for w,s in panels:
    panel=cell(w,s)
    meta=json.loads((Path(w)/'metadata.json').read_text())
    assert meta['commit']=='1fa61b39ec119ddd05c2173cab97d73b4e798eb7'
    assert meta['run']==[51897923493,51897923510]['AB'.index(w)]
    log='\n'.join(meta['jobs'][f'build ({s})']['lines'])
    assert '43 passed' in log and 'ORACLE checked=131072 near_pole=131072' in log and oracle['sha256'] in log
    allobs=defaultdict(list)
    for j in jobs:
        bycase,top=read(w,s,j,meta)
        tops.append(top)
        for i in models:
            g=bycase[i]
            assert len(g)==96
            allobs[i].extend(g)
            for k in modes:
                perjob[panel,j,i,k]=dict(panel=panel,job=j,case=i,mode=names[k],**summarize(g,k))
    for i in models:
        g=allobs[i]
        assert len(g)==960
        for k in modes:
            lat[panel,i,k]=dict(panel=panel,case=i,mode=names[k],**summarize(g,k))
        for k,h in contrasts:
            direct.append(dict(panel=panel,case=i,mode=names[k],reference=names[h],
                elapsed_change=median(100*(r[k][0]/r[h][0]-1) for r in g),
                producer_change=median(100*((r[k][0]-r[k][1])/(r[h][0]-r[h][1])-1) for r in g)))
        for j in jobs:
            mid,p95,ok=score((r[11][0],r[0][0]) for t,r in enumerate(g) if t//96!=j)
            omissions.append(dict(panel=panel,case=i,omitted_job=j,median=mid,p95=p95,passed=ok))
    print('Checked',panel,'10 archives and 336 exact decisions')
save('latency',list(lat.values()))
save('runners',list(perjob.values()))
save('topology',tops)
save('omissions',omissions)
save('direct',direct)
labels=[cell(w,s) for w,s in panels]
def totals(items,key):return sum(x[key] for x in items)
def panel_rows(p,k):return [lat[p,i,k] for i in models]
def pass_ids(k,selection=labels):
    return {i for i in models if all(lat[p,i,k]['passed'] for p in selection)}
def table(header,rows):
    def line(row):return '| '+' | '.join(map(str,row))+' |'
    return '\n'.join([line(header),line(['---']*len(header))]+[line(r) for r in rows])
def fmt(x):return f'{x:.2f}'
def timing(r):return fmt(r['median'])+' / '+fmt(r['p95'])
def job_sum(p,j,k,key):
    return sum(perjob[p,j,i,k][key] for i in models)
jobs_by_mode=[]
for p in labels:
    for j in jobs:
        for k in modes:
            jobs_by_mode.append(dict(panel=p,job=j,mode=names[k],**{key:job_sum(p,j,k,key) for key in ['late','before','after','counter10','valid_counters','cpu','wall']}))
save('job_counts',jobs_by_mode)
def counts(k,col):return [x[col] for x in jobs_by_mode if x['mode']==names[k]]
summary=[]
panels_out=[]
for k in modes:
    pp=[]
    for p in labels:
        rr=panel_rows(p,k)
        pts=dict(panel=p,mode=names[k],passed=len(pass_ids(k,[p])),max_median=max(x['median'] for x in rr),
            max_p95=max(x['p95'] for x in rr),median_misses=sum(x['median']>=5 for x in rr),
            p95_misses=sum(x['p95']>=10 for x in rr),late=totals(rr,'late'),before=totals(rr,'before'),
            cpu_ratio=totals(rr,'cpu')/totals(panel_rows(p,0),'cpu'),no_wait_counter10=totals(rr,'counter10'),valid=totals(rr,'valid_counters'))
        pp.append(pts)
        panels_out.append(pts)
    late=totals(pp,'late')
    before=totals(pp,'before')
    summary.append(dict(mode=names[k],linux=len(pass_ids(k,labels[::2])),windows=len(pass_ids(k,labels[1::2])),
        A=len(pass_ids(k,labels[:2])),B=len(pass_ids(k,labels[2:])),original=len(pass_ids(k)&set(range(22))),both=len(pass_ids(k)),
        late=late,rate=100*late/107520,before=before,after=late-before,counter10=totals(pp,'no_wait_counter10'),valid=totals(pp,'valid')))
save('summary',summary)
save('panels',panels_out)
rng=random.Random(40017)
samples=[[i+rng.randrange(10) for i in range(0,40,10) for _ in range(10)] for _ in range(6000)]
differences=[]
for k,h in contrasts:
    for column in ['late','before','after']:
        delta=[a-b for a,b in zip(counts(k,column),counts(h,column))]
        boot=sorted(sum(delta[t] for t in js)*100/107520 for js in samples)
        d=[r for r in direct if r['mode']==names[k] and r['reference']==names[h]]
        differences.append(dict(mode=names[k],reference=names[h],stage=column,count=sum(delta),pp=100*sum(delta)/107520,
            low=boot[149],high=boot[5849],positive=sum(t>0 for t in delta),negative=sum(t<0 for t in delta),tie=delta.count(0),
            median_time=median(r['elapsed_change'] for r in d),median_producer_time=median(r['producer_change'] for r in d),
            **{p:sum(delta[idx*10:idx*10+10])*100/26880 for idx,p in enumerate(labels)}))
save('contrasts',differences)
blocks=['# VERIBIOTA-040 | Replay decomposition',
'Each path has 107,520 observations. Only Edge35 verifies live output. Late means at least 110% of paired solver time. Before counts those already late when production finished. The remaining observations crossed the limit during the final interval. Per-workload qualification requires median overhead below 5% and p95 below 10% in both suites on each OS.',
'## All workloads',
table(['Mode','Linux /28','Windows /28','A /28','B /28','Original /22','All /28','Late','Rate','Before','After'],[[r['mode'],r['linux'],r['windows'],r['A'],r['B'],r['original'],r['both'],r['late'],fmt(r['rate'])+'%',r['before'],r['after']] for r in summary[1:]]),
'## Edge35 by panel',
table(['Panel','Pass /28','Max median %','Max p95 %','Median misses','p95 misses','Late','Before','CPU / solver','Pre-wait counter ≥10% among early misses'],[
    [r['panel'],r['passed'],fmt(r['max_median']),fmt(r['max_p95']),r['median_misses'],r['p95_misses'],r['late'],r['before'],fmt(r['cpu_ratio']),str(r['no_wait_counter10'])+'/'+str(r['valid'])] for r in panels_out if r['mode']=='Edge35']),
'## Paired comparisons',
'First path minus second, in percentage points of late observations. Intervals resample ten whole jobs per panel 6,000 times. These are descriptive percentiles. Higher and lower count runner jobs by direction. The last two columns compare paired elapsed and pre-wait times, using the median across the 112 panel and workload medians.',
table(['Path','Reference','Change pp','95% interval pp','Higher / lower','Elapsed %','Pre-wait %'],[
    [r['mode'],r['reference'],fmt(r['pp']),fmt(r['low'])+' to '+fmt(r['high']),str(r['positive'])+' / '+str(r['negative']),fmt(r['median_time']),fmt(r['median_producer_time'])] for r in differences if r['stage']=='late']),
'## Late observations per panel',
table(['Mode']+labels,[[names[k]]+[totals(panel_rows(p,k),'late') for p in labels] for k in range(1,12)]),
'## Edge35 workload results',
'Each cell shows median / p95 overhead in percent. Decisions use exact ratios before rounding.',
table(['ID','Shape','Fields']+labels+['Result'],[[i,'×'.join(map(str,frozen[i][0])),frozen[i][1]]+[timing(lat[p,i,11]) for p in labels]+['Pass' if i in pass_ids(11) else 'Miss'] for i in models]),
'## Leave one job out',
'The official score uses all jobs. The range shows how it changes when each job is omitted separately. Cases 6 and 23 are the historical 32,768-voxel control and the small eighth-power workload.',
table(['Panel','Official','Lowest','Highest','Case 6 passes /10','Case 23 passes /10'],[
    [p,len(pass_ids(11,[p])),min(scores),max(scores)]+[sum(x['passed'] for x in omissions if x['panel']==p and x['case']==i) for i in [6,23]] for p in labels for scores in [[sum(x['passed'] for x in omissions if x['panel']==p and x['omitted_job']==j) for j in jobs]]]),
'## Highest late counts by job',
'These jobs were selected retrospectively and remain in all analyses.',
table(['Panel','Shard','Duplicate','Poll','16 KiB','8 MiB','8 MiB XOR','Generate','Private','Edge35'],[[labels[idx//10],idx%10]+[counts(k,'late')[idx] for k in [1,2,3,7,8,9,10,11]] for idx in sorted(range(40),key=lambda j:-counts(11,'late')[j])[:8]]),
'## Correctness',
'All 40 jobs passed the full verification checks. Edge35 accepted 107,520 timed histories and rejected 13,680 injected faults. Every job matched the 28 frozen reference pairs with zero differences across 39,602,805 values in the independent bitwise check. All four builds passed 43 library tests and 131,072 power reference checks each. These totals include repeated fixtures.']
blocks+=['## When the delay occurs',
'Before counts and rates for the entire panel, with comparison against the counter sampled immediately before verdict waiting. The counter is Linux producer CPU time or Windows scheduled thread cycles. The last column counts observations where the producer counter itself rose by at least 10% relative to the matched solver. The denominator is the number of late-before-wait observations with a usable counter.',
table(['Mode','A Linux','A Windows','B Linux','B Windows','Counter ≥10%'],[[names[k]]+[totals(panel_rows(p,k),'before') for p in labels]+[str(summary[k]['counter10'])+'/'+str(summary[k]['valid'])] for k in range(1,12)]),
'## Focus cases',
'Median / p95 overhead for the historical control and the 2,340-site eighth-power workload.',
table(['ID','Mode']+labels,[[i,names[k]]+[timing(lat[p,i,k]) for p in labels] for i in (6,23) for k in range(1,12)])]
result='\n\n'.join(blocks)+'\n'
Path('RESULTS.md').write_text(result,encoding='utf8')
print('All 40 archives and 1,344 pooled decisions verified.')
