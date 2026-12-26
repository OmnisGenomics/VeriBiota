"""Offline VERIBIOTA-057 replay. Use Python 3.11+ with assertions enabled."""
from collections import Counter,defaultdict,deque
from fractions import Fraction
from hashlib import sha256
from math import prod
from pathlib import Path
from random import Random
from statistics import median
from zipfile import ZipFile
import csv, json,os

if not __debug__:raise RuntimeError('Enable assertions')
os.chdir(Path(__file__).resolve().parent)
pin='c7b10f62cbd29b0755fbd81b8204cee24d540979'
modes='Solver Duplicate Immediate Spin Wide Early Ready Both'.split()
targets='bare solver publish both'.split()
cases=[0,9,14,15,22,23,24,25]
signatures={}
cells=[]; panels=[]; audits=[]; byjob=[]; positions=[]
diagnostic=[]; paired=[]; job_diag=[]
primary=defaultdict(list)
identities=set()
def out(name,rows):
    with open(name+'.csv','w',newline='') as f:
        w=csv.DictWriter(f,fieldnames=rows[0])
        w.writeheader()
        w.writerows(rows)
def q(values,p=95):
    a=sorted(values)
    i,k=divmod((len(a)-1)*p,100)
    return (a[i]*(100-k)+a[min(i+1,len(a)-1)]*k)/100
def ratio(t,b):
    return 100*(t-b)/b
def gate(rows):
    a=[Fraction(100*(t-b),b) for t,b in rows]
    m,z=median(a),q(a)
    return float(m),float(z),int(m<5 and z<10)
def schedule(seed,width,cycles):
    def shuffle():
        nonlocal seed
        a=list(range(width))
        for i in range(width-1,0,-1):
            seed=(6364136223846793005*seed+1)%(1<<64)
            j=(seed>>32)%(i+1)
            a[i],a[j]=a[j],a[i]
        return a
    template=[0,1,7,2,6,3,5,4] if width==8 else [0,1,3,2]
    for c in range(cycles):
        a=shuffle()
        for k,offset in enumerate(shuffle()):
            yield c,k,[a[(i+offset)%width] for i in template]
def topology(mask,core,pin,worker):
    assert pin==(mask & -mask) and (pin&core)==pin and mask&core==core
    assert mask&~core and worker==1<<((mask&~core).bit_length()-1)
def rowcheck(r,values,active,publish,ready=False):
    assert len(r)==25 and min(r)>=0 and all(type(v)==int for v in r)
    assert r[0]>r[1] and r[3]==0 and r[13]==int(active) and r[7]==(33*values if active else 0)
    if publish is not None:
        assert r[4]==(33*(1 if values<=32768 else 2 if values<=65536 else 4) if publish else 0)
    if ready:assert 1<=r[18]<=1025
    else:assert r[18]==0
    assert r[5]+r[8]<=r[0]+200
def read_meta(w):
    folder=Path('wave'+str(w))
    m=json.loads((folder/'provenance.json').read_text())
    assert (m['run'],m['commit'],m['wave'])==([52021162056,52021162012][w],pin,w+4)
    expected={f'results-{s}-{j}' for s in ('ubuntu-24.04','windows-2022') for j in range(10)}
    expected.update(f'diagnostic-{j}' for j in range(10))
    if w==0:expected.add('fixed')
    for a in m['artifacts']:
        name=a['name']
        expected.remove(name)
        assert a['id'] not in identities
        identities.add(a['id'])
        wf=a['workflow_run']
        assert wf['head_sha']==pin and wf['id']==m['run'] and wf['head_branch']=='perf/veribiota-057'
        assert wf['repository_id']==wf['head_repository_id']==1093945460
        raw=(folder/(name+'.zip')).read_bytes()
        assert len(raw)==a['size_in_bytes'] and 'sha256:'+sha256(raw).hexdigest()==a['digest']
    assert not expected and len(m['jobs'])==23-w
    for j in m['jobs']:
        assert j['conclusion']=='success'
        s='\n'.join(j['lines'])
        if j['name'].startswith('build'):
            assert 'FROZEN 552d3852dca985d1407eb7704927dab566d06ad4' in s
            assert '112 passed' in s and 'ORACLE checked=131072' in s
            assert 'eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6' in s
            if 'windows' in j['name']:assert 'PROBE SOURCE e14e71c9c4c74cf421f1f40e042e27c853f74fd69f702c9d6b586d8a238b3696' in s
        elif j['name']=='fixed':
            assert s.count('PROBE057 ')==160 and s.count('test result: ok. 1 passed')==20
            pairs=[tuple(map(int,line.split('PROBE057 ')[1].split()[:2])) for line in j['lines'] if 'PROBE057 ' in line]
            assert pairs==[(z,k) for k in range(10) for z in ([4,5] if k%2==0 else [5,4]) for _ in cases]
        else:
            assert s.count('VB055 ')==28 and 'test result: ok. 1 passed' in s
            if 'windows' in j['name']:assert s.count('PROBE057 ')==8
    return folder

def primary_panel(w,system,folder):
    wave=w+4
    panel=('Linux ' if system.startswith('ubuntu') else 'Windows ')+'AB'[w]
    groups=defaultdict(list)
    cpu=defaultdict(Counter)
    counts=defaultdict(Counter)
    for j in range(10):
        with ZipFile(folder/f'results-{system}-{j}.zip') as z:
            assert sorted(z.namelist())==['oracle.json',f'part-{j}.jsonl']
            oracle=json.loads(z.read('oracle.json'))
            assert oracle['sha256']=='eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6'
            lines=z.read(f'part-{j}.jsonl').splitlines()
        assert len(lines)==2688
        arch=set()
        for slot in range(28):
            c=(slot+j+11*wave)%28
            paths=[set() for _ in modes]
            for i,line in enumerate(lines[96*slot:96*(slot+1)]):
                r=json.loads(line)
                assert len(r)==22 and (r[0],r[9],r[11],r[12],r[18],r[19])==(j,c,0,wave,i,[0,0])
                sig=(r[1],r[2],r[4],r[10])
                assert signatures.setdefault(c,sig)==sig
                topology(r[8],*r[13:16])
                arch.add((r[3],r[8],*r[13:16]))
                if i==0:
                    f=r[2]; sites=prod(r[1]); values=sites*f; small=values<=16384
                    seq=schedule(55001+wave*99991+j*101+sites+f,8,6 if small else 12)
                    exact,fail=r[16:18]
                    assert exact[:2]==fail[:2]==[0,0]
                if not small or i%2==0:cy,_,order=next(seq)
                assert r[5]==cy and r[6]==order and r[16:18]==[exact,fail] and len(r[7])==8
                for k,a in enumerate(r[7]):
                    ready=small and k in (6,7) and i%2==1
                    rowcheck(a,values,k>=2,None,ready)
                    paths[k].add((a[12],a[15],ready))
                    cpu[k][j]+=a[2]
                    groups[k,c].append((j,i,r[7][0][0],a[0],a[0]-a[1],min(a[0],max(a[0]-a[1],a[5]+a[8])),r[7][1][0]))
                    if k==7 and system.startswith('windows') and c in cases:
                        primary[w,j,c].append((a[0],r[7][0][0]))
            for k in range(2,8):
                assert exact[k]==33*values*len({(a,b) for a,_,b in paths[k]})
                assert fail[k]==11*f*len(paths[k])
                counts[k].update(valid=96,rejected=fail[k],bitwise=exact[k])
        assert len(arch)==1
    for k,name in enumerate(modes):
        scores=[]
        for c in range(28):
            g=groups[k,c]
            assert len(g)==960
            m,p,passed=gate([(t,b) for j,i,b,t,d,f,h in g])
            late=sum(10*t>=11*b for j,i,b,t,d,f,h in g)
            prod_late=sum(10*d>=11*b for j,i,b,t,d,f,h in g)
            worker_late=sum(10*d<11*b<=10*f for j,i,b,t,d,f,h in g)
            s=dict(panel=panel,case=c,mode=name,n=len(g),median=m,p95=p,passed=passed,late=late,production=prod_late,
                worker=worker_late,handoff=late-prod_late-worker_late,late_vs_both=sum(10*t>=11*max(b,h) for j,i,b,t,d,f,h in g),
                no_handoff_p95=q(ratio(f,b) for j,i,b,t,d,f,h in g),producer_p95=q(ratio(d,b) for j,i,b,t,d,f,h in g))
            cells.append(s);scores.append(s)
            if k==7:
                for j in range(10):
                    byjob.append(dict(panel=panel,case=c,job=j,late=sum(10*x[3]>=11*x[2] for x in g if x[0]==j),
                        omit_p95=q(ratio(x[3],x[2]) for x in g if x[0]!=j)))
                sig=signatures[c]
                if prod(sig[0])*sig[1]<=16384:
                    for pos in [0,1]:
                        sub=[(x[3],x[2]) for x in g if x[1]%2==pos]
                        med,z,ok=gate(sub)
                        positions.append(dict(panel=panel,case=c,position=pos+1,median=med,p95=z,late=sum(10*t>=11*b for t,b in sub)))
        used=sum(cpu[k].values());reference=sum(cpu[2].values())
        missed=[s['case'] for s in scores if not s['passed']]
        summary=dict(panel=panel,mode=name,passed=28-len(missed),miss=' '.join(map(str,missed)),
            median=max(s['median'] for s in scores),p95=max(s['p95'] for s in scores),saving=100*(reference-used)/reference,
            cpu_ns=used,immediate_ns=reference,cpu_pass=int(100*used<=78*reference),jobs=sum(100*cpu[k][j]<=78*cpu[2][j] for j in range(10)))
        panels.append(summary)
        if k>=2:audits.append(dict(panel=panel,mode=name,**counts[k]))
        if k==7:print('PRIMARY',summary,flush=True)

for w in [0,1]:
    folder=read_meta(w)
    for system in ('ubuntu-24.04','windows-2022'):primary_panel(w,system,folder)
assert len(identities)==61 and len(signatures)==28 and len(cells)==896
assert signatures[0]==signatures[8] and signatures[7]==signatures[9]
totals={k:sum(t[k] for t in audits) for k in ['valid','rejected','bitwise']}
print('AUDITS',totals,flush=True)
assert list(totals.values())==[645120,409222,19050919404]
assert [(r['panel'],r['case']) for r in cells if r['mode']=='Both' and not r['passed']]==[('Windows A',19),('Windows B',8)]
out('panels',panels);out('workloads',cells);out('jobs',byjob);out('positions',positions);out('audits',audits)

D=defaultdict(list)
def observation(pre,t,post):
    b=pre[0]+post[0]
    p=t[0]-t[1]
    f=max(p,min(t[0],t[5]+t[8]))
    u=pre[9]+post[9]
    assert u>0
    return (ratio(2*t[0],b),ratio(2*p,b),200*t[1]/b,ratio(2*t[9],u),
        int(20*t[0]>=11*b),int(20*p>=11*b),int(20*p<11*b<=20*f),int(20*f<11*b<=20*t[0]),
        int(10*t[0]>=11*pre[0]),int(10*t[0]>=11*post[0]),int(10*t[0]>=11*max(pre[0],post[0])),
        ratio(t[0],pre[0]),ratio(t[0],post[0]),max(t[5]-t[10],0)/1000,(f-p)/1000,(t[0]-f)/1000,
        int(10*max(pre[0],post[0])>=11*min(pre[0],post[0])))
def probe(fixed,w,j):
    zpath=Path('wave0/fixed.zip') if fixed else Path(f'wave{w}/diagnostic-{j}.zip')
    wave=w+4
    with ZipFile(zpath) as z:
        assert len(z.namelist())==(20 if fixed else 1)
        it=iter(z.read(f'probe-{wave}-{j}.jsonl').splitlines())
    for ix in range(8):
        c=cases[(ix+j+3*wave)%8]
        shape,fields,producer,replay=signatures[c]
        size=prod(shape)*fields
        width=2 if size<=16384 else 1
        for cy,rnd,order in schedule(57001+wave*99991+j*101+c,4,24//width):
            for position,kind in enumerate(order):
                r=json.loads(next(it))
                assert len(r)==18 and r[:5]==[wave,j,c,shape,fields] and r[6:8]==[producer,replay]
                assert r[12:16]==[cy,rnd,position,kind]
                topology(*r[8:12])
                legs=r[17]
                assert len(legs)==len(r[16])==3
                for leg,group in enumerate(legs):
                    assert len(group)==width and sum(v[2] for v in group)==r[16][leg]
                    for pos,v in enumerate(group):
                        active=leg==1 and kind==3
                        rowcheck(v,size,active,leg==1 and kind>=2,active and pos==1)
                for i,triple in enumerate(zip(*legs,strict=True)):
                    g=D[fixed,w,j,c,kind]
                    assert len(g)==(4*cy+rnd)*width+i
                    g.append(observation(*triple))
    assert next(it,None) is None

for fixed in [False,True]:
    for w in [0,1]:
        for j in range(10):probe(fixed,w,j)
assert len(D)==1280 and all(len(x)==96 for x in D.values())
def describe(g):
    x=list(zip(*g))
    return dict(n=len(g),median=median(x[0]),p95=q(x[0]),producer_median=median(x[1]),tail_median=median(x[2]),cycles_median=median(x[3]),
        late=sum(x[4]),producer_late=sum(x[5]),worker_late=sum(x[6]),handoff_late=sum(x[7]),late_before=sum(x[8]),late_after=sum(x[9]),late_both=sum(x[10]),
        before_p95=q(x[11]),after_p95=q(x[12]),receipt_delay_us=median(x[13]),replay_after_us=median(x[14]),handoff_us=median(x[15]),refs_far=sum(x[16]))

for index,panel in enumerate(['Hosted A','Hosted B','Fixed A','Fixed B','Hosted','Fixed']):
    fixed=panel.startswith('Fixed')
    keys=[(w,j) for w in ([index%2] if index<4 else [0,1]) for j in range(10)]
    rng=Random(57000+index)
    draws=[[s+rng.randrange(10) for s in range(0,len(keys),10) for _ in range(10)] for _ in range(4000)] if not fixed else []
    for c in ['all',*cases]:
        ids=cases if c=='all' else [c]
        data={k:[[u for case in ids for u in D[fixed,w,j,case,k]] for w,j in keys] for k in range(4)}
        for k in range(4):
            summary=dict(panel=panel,case=c,mode=targets[k],**describe([u for g in data[k] for u in g]))
            diagnostic.append(summary)
            assert summary['late']==summary['producer_late']+summary['worker_late']+summary['handoff_late']
            if c=='all' and index>=4:print('CONTROL',panel,targets[k],summary,flush=True)
        if index>=4:
            for ix,(w,j) in enumerate(keys):
                prim=[v for case in ids for v in primary[w,j,case]]
                t=dict(panel=panel,suite='AB'[w],shard=j,case=c,n=len(prim),primary_late=sum(10*a>=11*b for a,b in prim))
                for k,m in enumerate(targets):
                    t[m+'_late']=sum(v[4] for v in data[k][ix])
                for z,label in enumerate(['total','production','tail','cycles']):
                    t[label+'_delta']=median(b[z]-a[z] for a,b in zip(data[2][ix],data[3][ix],strict=True))
                job_diag.append(t)
                if c=='all':print('SCHEDULE',t,flush=True)
        for left,right in [(0,1),(1,2),(2,3),(1,3)]:
            gs=[list(zip(a,b,strict=True)) for a,b in zip(data[left],data[right],strict=True)]
            matches=[p for g in gs for p in g]
            result=dict(panel=panel,case=c,left=targets[left],right=targets[right],n=len(matches))
            for z,label in enumerate(['total','production','tail','cycles']):
                result[label+'_delta']=median(b[z]-a[z] for a,b in matches)
            result['jobs_positive']=sum(median(b[0]-a[0] for a,b in g)>0 for g in gs)
            delta=[sum(b[4]-a[4] for a,b in g) for g in gs]
            result['late_jobs_positive']=sum(v>0 for v in delta)
            result['rate_delta']=100*sum(delta)/len(matches)
            boot=sorted(100*sum(delta[z] for z in draw)/len(matches) for draw in draws)
            result['low']=boot[99] if draws else None
            result['high']=boot[3899] if draws else None
            paired.append(result)
            if c=='all' and index>=4:print('DELTA',result,flush=True)
assert len(paired)==len(diagnostic)==216
assert [v['late'] for v in diagnostic if v['panel']=='Hosted' and v['case']=='all']==[141,203,203,1461]
out('diagnostic',diagnostic);out('paired',paired);out('schedules',job_diag)
obj=dict(panels=panels,cells=cells,positions=positions,diagnostic=diagnostic,paired=paired,jobs=job_diag,totals=totals,byjob=byjob)
page=Path('report.html.in').read_text().replace('__DATA__',json.dumps(obj,separators=(',',':'),allow_nan=False).replace('</','<\\/'))
Path('VERIBIOTA-057.html').write_text(page,encoding='utf8')
print('Validated 896 primary cells, 216 diagnostic cells and 216 paired contrasts.')
