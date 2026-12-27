"""Exploratory CPU sensitivity after recording Windows B. All jobs remain in scoring."""
import csv, json
from collections import Counter
from math import gcd, prod
from pathlib import Path
from random import Random
from zipfile import ZipFile
ROOT=Path(__file__).resolve().parent
NAMES={2:'immediate',4:'wide',5:'early',6:'both',7:'pause'}
GROUPS=['all','small','midsize','large']

def raw(w,os,j):
    path=ROOT/f'wave{w}/results-{os}-{j}.zip'
    data={g:Counter() for g in GROUPS}
    data.update({c:Counter() for c in range(28)})
    step=0
    with ZipFile(path) as z:
        for line in z.open(f'part-{j}.jsonl'):
            r=json.loads(line)
            assert r[0]==j and r[12]==w+8
            size=prod(r[1])*r[2]
            c=r[9]
            name='large' if size>32768 else ('midsize' if size>16384 else 'small')
            item={'calls':1}
            for k,key in NAMES.items():
                item[key]=r[7][k][2]
                step=gcd(step,item[key])
            item['both_zero']=int(item['both']==0)
            item['immediate_zero']=int(item['immediate']==0)
            for key in (name,'all',c):data[key].update(item)
    assert data['all']['calls']==2688
    assert data['all']==sum((data[g] for g in GROUPS[1:]),Counter())
    return data,step,r[3]

def saving(group,key='both'):
    base=group['immediate']
    return 100*(base-group[key])/base if base else None

def describe(g):
    return dict(calls=g['calls'],**{k+'_ns':g[k] for k in NAMES.values()},
        saving_pct=saving(g),both_minus_early_ns=g['both']-g['early'],
        excess_ns=(100*g['both']-78*g['immediate'])/100,
        both_zero=g['both_zero'],immediate_zero=g['immediate_zero'])

def draws(gs,seed):
    rand=Random(seed)
    count=0
    savings=[]
    for _ in range(4000):
        indices=[rand.randrange(10) for j in gs]
        ref=sum(gs[j]['immediate'] for j in indices)
        t=sum(gs[j]['both'] for j in indices)
        count+=int(100*t<=78*ref)
        savings.append(100*(ref-t)/ref)
    savings.sort()
    return dict(draws=4000,cpu_pass=count,low=savings[99],high=savings[3899])

def panel(w,system):
    os='Windows' if system.startswith('windows') else 'Linux'
    tag=os+' '+'AB'[w]
    results=[raw(w,system,j) for j in range(10)]
    total={k:sum((r[0][k] for r in results),Counter()) for k in results[0][0]}
    jobs=[]
    for j,(data,gcd_ns,backend) in enumerate(results):
        rest=total['all']-data['all']
        jobs.append(dict(panel=tag,job=j,isa=backend,observed_gcd_ns=gcd_ns,**describe(data['all']),
                    omit_saving_pct=saving(rest),omit_pass=int(100*rest['both']<=78*rest['immediate'])))
    groups=[dict(panel=tag,group=g,**describe(total[g])) for g in total]
    sensitivity=dict(panel=tag,**draws([r[0]['all'] for r in results],59050+2*w+(os=='Windows')))
    return groups,jobs,sensitivity

def main():
    assert __debug__
    with (ROOT/'panels.csv').open(newline='') as f:
        check={r['panel']:r for r in csv.DictReader(f) if r['mode']=='Both'}
    jobs,groups,draws_all=[],[],[]
    for w in (0,1):
        for system in ('ubuntu-24.04','windows-2022'):
            rows,js,sens=panel(w,system)
            totals=rows[0]
            q=check[totals['panel']]
            assert int(q['cpu_ns'])==totals['both_ns'] and int(q['immediate_ns'])==totals['immediate_ns']
            assert abs(float(q['saving'])-totals['saving_pct'])<1e-10
            assert sum(j['immediate_ns'] for j in js)==totals['immediate_ns']
            jobs.extend(js);groups.extend(rows);draws_all.append(sens)
    for label,rows in [('jobs',jobs),('groups',groups),('sensitivity',draws_all)]:
        with (ROOT/('cpu_'+label+'.csv')).open('w',newline='',encoding='utf8') as f:
            w=csv.DictWriter(f,fieldnames=rows[0]);w.writeheader();w.writerows(rows)
    print("CPU components matched all four panels.")
if __name__=='__main__':main()
