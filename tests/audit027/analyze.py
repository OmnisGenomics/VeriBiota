"""Run with Python 3.10+ in the directory containing the downloaded results-* ZIPs."""
import collections,csv,itertools,json,math,statistics,zipfile
from pathlib import Path
def percent(x,p):
    x=sorted(x)
    k=(len(x)-1)*p
    return x[int(k)]+(x[math.ceil(k)]-x[int(k)])*(k-int(k))
scenes=list(itertools.product([425,4160,32768,195360],[1,3]))
names=['off','control','portable','simd','async']
rows=collections.defaultdict(list)
hashes={}
for os in ['ubuntu-24.04','windows-2022']:
    for shard in range(10):
        path=Path(f'results-{os}-{shard}.zip')
        with zipfile.ZipFile(path) as z:
            data=z.read(f'part-{shard}.jsonl').splitlines()
        assert len(data)==800
        groups=collections.defaultdict(list)
        for raw in data:
            sid,n,f,isa,digest,cycle,order,measure=json.loads(raw)
            assert sid==shard and (n,f) in scenes and isa in ('avx512','avx2')
            assert len(digest)==64 and hashes.setdefault((n,f),digest)==digest
            assert sorted(order)==list(range(5)) and len(measure)==5 and 0<=cycle<10
            assert all(wall>=tail>=0 and wall>0 and cpu>=0 and status==0 for wall,tail,cpu,status in measure)
            groups[n,f,cycle].append(order)
            rows[os,n,f].append((sid,isa,measure))
        assert len(groups)==80
        for group in groups.values():
            assert len(group)==10
            assert all(collections.Counter(col)=={x:2 for x in range(5)} for col in zip(*group))
            assert collections.Counter(pair for v in group for pair in zip(v,v[1:]))=={p:2 for p in itertools.permutations(range(5),2)}
def metrics(os,n,f,group,k):
    times=[m[k] for _,_,m in group]
    w,t,c,_=zip(*times)
    overhead=[100*(v/m[0][0]-1) for v,(_,_,m) in zip(w,group)]
    med=statistics.median(overhead)
    p95=percent(overhead,.95)
    return dict(os=os,sites=n,fields=f,mode=names[k],blocks=len(group),median_pct=med,p95_pct=p95,
                pass_both=int(med<5 and p95<10),median_ms=statistics.median(w)/1e6,
                tail_ms=statistics.median(t)/1e6,tail_p95_ms=percent(t,.95)/1e6,
                cpu_ms_mean=sum(c)/len(c)/1e6,cores=sum(c)/sum(w),
                payload_GB_s=n*f*33*8*len(w)/sum(w),digest=hashes[n,f])
def save(file,data):
    with open(file,'w',newline='') as f:
        out=csv.DictWriter(f,fieldnames=data[0])
        out.writeheader()
        for row in data:out.writerow({k:round(v,6) if isinstance(v,float) else v for k,v in row.items()})
summary=[]
by_runner=[]
for (os,n,f),g in sorted(rows.items()):
    assert len(g)==1000
    for k in range(5):
        summary.append(metrics(os,n,f,g,k))
        for i in range(10):
            sub=[r for r in g if r[0]==i]
            assert len(sub)==100 and len(set(r[1] for r in sub))==1
            by_runner.append(dict(shard=i,isa=sub[0][1],**metrics(os,n,f,sub,k)))
save('summary.csv',summary)
save('per-runner.csv',by_runner)
for r in summary:
    if r['mode']=='async':
        print(r['os'],r['sites'],r['fields'],*[round(r[k],3) for k in ['median_pct','p95_pct','tail_ms','cores','payload_GB_s']])
