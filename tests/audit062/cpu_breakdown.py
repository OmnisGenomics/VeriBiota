"""Fused process CPU sensitivity and timing phases. All jobs remain in scoring."""
import csv, json
from collections import Counter
from math import gcd, prod
from pathlib import Path
from random import Random
from statistics import median,quantiles
from zipfile import ZipFile
ROOT=Path(__file__).resolve().parent
NAMES={2:'immediate',4:'wide',5:'fused',6:'both',7:'fusedboth'}
GROUPS=['all','small','midsize','large']

def raw(w,os,j):
    path=ROOT/f'wave{w}/results-{os}-{j}.zip'
    data={g:Counter() for g in GROUPS}
    data.update({c:Counter() for c in range(28)})
    step=0
    seen={c:[] for c in range(28)}
    with ZipFile(path) as z:
        for line in z.open(f'part-{j}.jsonl'):
            r=json.loads(line)
            assert r[0]==j and r[12]==w+14
            solver=r[7][0][0]
            a=r[7][5]
            end=a[0]
            prod_end=end-a[1]
            phase=('timely' if 10*end<11*solver else 'production' if 10*prod_end>=11*solver else
                   'worker' if 10*(a[5]+a[8])>=11*solver else 'handoff')
            seen[r[9]].append((phase,10*a[8]>=11*solver,max(0,a[5]-a[10]),a[8],solver,a[1]))
            size=prod(r[1])*r[2]
            c=r[9]
            name='large' if size>32768 else ('midsize' if size>16384 else 'small')
            item={'calls':1}
            for k,key in NAMES.items():
                item[key]=r[7][k][2]
                step=gcd(step,item[key])
            item['fused_zero']=int(item['fused']==0)
            item['immediate_zero']=int(item['immediate']==0)
            for key in (name,'all',c):data[key].update(item)
    assert data['all']['calls']==2688
    assert data['all']==sum((data[g] for g in GROUPS[1:]),Counter())
    assert data['all']==sum((data[g] for g in range(28)),Counter())
    assert all(data[g]['calls']==96 for g in range(28))
    return data,step,r[3],seen

def span_row(tag,case,job,observations):
    worker=[a for a in observations if a[0]=='worker']
    counts=Counter(a[0] for a in observations)
    return dict(panel=tag,case=case,job=job,n=len(observations),production=counts['production'],
        worker=counts['worker'],handoff=counts['handoff'],timely=counts['timely'],
        worker_over=sum(a[1] for a in worker),all_over=sum(a[1] for a in observations),
        worker_receipt_us=median(a[2] for a in worker)/1000 if worker else '',
        worker_remaining_us=median(a[5] for a in worker)/1000 if worker else '',
        worker_span_p95=quantiles([100*(a[3]-a[4])/a[4] for a in observations],n=100,method='inclusive')[94])

def saving(group,key='fused'):
    base=group['immediate']
    return 100*(base-group[key])/base if base else None

def describe(g):
    return dict(calls=g['calls'],**{k+'_ns':g[k] for k in NAMES.values()},
        saving_pct=saving(g),fused_minus_wide_ns=g['fused']-g['wide'],
        excess_ns=(100*g['fused']-78*g['immediate'])/100,
        fused_zero=g['fused_zero'],immediate_zero=g['immediate_zero'])

def draws(gs,seed):
    rand=Random(seed)
    count=0
    savings=[]
    for _ in range(4000):
        indices=[rand.randrange(10) for j in gs]
        ref=sum(gs[j]['immediate'] for j in indices)
        t=sum(gs[j]['fused'] for j in indices)
        count+=int(100*t<=78*ref)
        savings.append(100*(ref-t)/ref)
    savings.sort()
    return dict(draws=4000,cpu_pass=count,low=savings[99],high=savings[3899])

def panel(w,system):
    os='Windows' if system.startswith('windows') else 'Linux'
    tag=os+' '+'ABC'[w]
    results=[raw(w,system,j) for j in range(10)]
    total={k:sum((r[0][k] for r in results),Counter()) for k in results[0][0]}
    jobs=[]
    spans=[span_row(tag,c,'all',[a for r in results for a in r[3][c]]) for c in range(28)]
    for j,(data,gcd_ns,backend,seen) in enumerate(results):
        spans.extend(span_row(tag,c,j,seen[c]) for c in range(28))
        rest=total['all']-data['all']
        jobs.append(dict(panel=tag,job=j,isa=backend,observed_gcd_ns=gcd_ns,**describe(data['all']),
                    omit_saving_pct=saving(rest),omit_pass=int(100*rest['fused']<=78*rest['immediate'])))
    groups=[dict(panel=tag,group=g,**describe(total[g])) for g in total]
    sensitivity=dict(panel=tag,**draws([r[0]['all'] for r in results],62050+2*w+(os=='Windows')))
    return groups,jobs,sensitivity,spans

def main():
    if not __debug__: raise RuntimeError('Enable assertions')
    with (ROOT/'panels.csv').open(newline='',encoding='utf8') as f:
        check={r['panel']:r for r in csv.DictReader(f) if r['mode']=='Fused'}
    jobs,groups,draws_all,spans=[],[],[],[]
    for w in range(3):
        for system in ('ubuntu-24.04','windows-2022'):
            rows,js,sens,phase=panel(w,system)
            spans.extend(phase)
            totals=rows[0]
            q=check[totals['panel']]
            assert int(q['cpu_ns'])==totals['fused_ns'] and int(q['immediate_ns'])==totals['immediate_ns']
            assert abs(float(q['saving'])-totals['saving_pct'])<1e-10
            assert sum(j['immediate_ns'] for j in js)==totals['immediate_ns']
            assert sum(j['fused_ns'] for j in js)==totals['fused_ns']
            assert sum(100*j['fused_ns']<=78*j['immediate_ns'] for j in js)==int(q['jobs'])
            jobs.extend(js);groups.extend(rows);draws_all.append(sens)
    with (ROOT/'workloads.csv').open(newline='',encoding='utf8') as f:
        original={(r['panel'],int(r['case'])):r for r in csv.DictReader(f) if r['mode']=='Fused'}
    for r in spans:
        if r['job']=='all':
            row=original[r['panel'],r['case']]
            for key in ['n','production','worker','handoff']:
                assert int(row[key])==r[key]
    with (ROOT/'stages.csv').open('w',newline='',encoding='utf8') as f:
        w=csv.DictWriter(f,fieldnames=spans[0]);w.writeheader();w.writerows(spans)
    for label,rows in [('jobs',jobs),('groups',groups),('sensitivity',draws_all)]:
        with (ROOT/('cpu_'+label+'.csv')).open('w',newline='',encoding='utf8') as f:
            w=csv.DictWriter(f,fieldnames=rows[0]);w.writeheader();w.writerows(rows)
    print("CPU components matched all six panels.")
if __name__=='__main__':main()
