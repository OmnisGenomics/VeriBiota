"""Independent raw Windows check. Index calls by recorded round and position.

This decoder uses raw integer times and does not import the primary decoder,
its grouping code, its schedule generator or any statistics helper from it.
"""
import csv, json
from collections import defaultdict
from math import isclose
from pathlib import Path
from statistics import median, quantiles
from zipfile import ZipFile

if not __debug__:raise RuntimeError("Assertions must be enabled")
ROOT=Path(__file__).resolve().parent
MODES='solver publish final periodic spin private live both'.split()
CASES=('8','23','24','27')
PLACES=('split','sibling')
def read(table):
    with (ROOT/(table+'.csv')).open(encoding='utf8',newline='') as f:
        return list(csv.DictReader(f))
def equal(row,checks):
    for field,x in checks.items():
        assert isclose(float(row[field]),x,abs_tol=1e-8,rel_tol=1e-10),(field,x,row)

def raw():
    blocks=defaultdict(dict)
    for env in ('Hosted','Fixed','Order'):
        paths={'Hosted':sorted(ROOT.glob('wave[01]/diagnostic-*.zip')),
               'Fixed':[ROOT/'fixed.zip'],'Order':[ROOT/'crossover.zip']}[env]
        for path in paths:
            with ZipFile(path) as z:
                for name in z.namelist():
                    series={}
                    for line in z.open(name):
                        r=json.loads(line)
                        w,j,c=r[:3]
                        k=(w,j,str(c))
                        place=PLACES[r[-1]]
                        start=series.setdefault(k,place)
                        origin=env if env!='Order' else start+'_first'
                        mode=MODES[r[15]]
                        group=blocks[origin,place,mode]
                        for pos,(a,t,b) in enumerate(zip(*r[17],strict=True)):
                            key=(*k,r[12],r[13],pos)
                            assert key not in group
                            d=(a[0]+b[0])/2
                            prod=t[0]-t[1]
                            finish=max(prod,min(t[0],t[5]+t[8]))
                            late=(10*t[0]>=11*d)
                            phase=0 if not late else 1 if 10*prod>=11*d else 2 if 10*finish>=11*d else 3
                            group[key]=(100*(t[0]/d-1),100*(prod/d-1),100*t[1]/d,
                                        100*(2*t[9]/(a[9]+b[9])-1),int(late),phase,t[23],
                                        int(10*t[0]>=11*max(a[0],b[0])))
    assert len(blocks)==64 and sum(map(len,blocks.values()))==98304
    for (origin,place,mode),xs in blocks.items():
        assert len(xs)==(2560 if origin in ('Hosted','Fixed') else 512)
        assert xs.keys()==blocks[origin,'split','solver'].keys()
    return blocks

def verify(blocks):
    def group(row,place,mode,origin=None):
        parts=row['panel'].split() if not origin else [origin]
        start=blocks[parts[0],place,mode]
        keys=sorted(k for k in start if (row['case']=='all' or k[2]==row['case']) and
                    (len(parts)==1 or k[0]==(8 if parts[1]=='A' else 9)))
        return [start[k] for k in keys]
    def difference(a,b):
        pairs=list(zip(a,b,strict=True))
        v=[median(y[col]-x[col] for x,y in pairs) for col in (0,1,2,3,6)]
        rate=sum(y[4]-x[4] for x,y in pairs)/len(pairs)*100
        return dict(n=len(a),total_delta=v[0],production_delta=v[1],tail_delta=v[2],
                    cycles_delta=v[3],worker_cycles_delta=v[4],rate_delta=rate)
    for name,count in [('diagnostic',480),('paired',540),('placement',240),('crossover',40)]:
        rows=read(name)
        assert len(rows)==count
        for r in rows:
            if name=='diagnostic':
                v=group(r,r['place'],r['mode'])
                stats=list(zip(*v))
                equal(r,dict(n=len(v),median=median(stats[0]),p95=quantiles(stats[0],n=100,method='inclusive')[94],
                    producer_median=median(stats[1]),tail_median=median(stats[2]),cycles_median=median(stats[3]),
                    late=sum(stats[4]),producer_late=stats[5].count(1),worker_late=stats[5].count(2),
                    handoff_late=stats[5].count(3),worker_cycles_median=median(stats[6]),late_both=sum(stats[7])))
            elif name=='paired':
                equal(r,difference(group(r,r['place'],r['left']),group(r,r['place'],r['right'])))
            elif name=='placement':
                equal(r,difference(group(r,'split',r['mode']),group(r,'sibling',r['mode'])))
            else:
                for first in ('sibling_first','split_first'):
                    result=difference(group(r,'split',r['mode'],first),group(r,'sibling',r['mode'],first))
                    equal(r,{'n':result['n'],**{first+'_'+v:result[v+'_delta'] for v in ('total','production','cycles','rate')}})
    print('Independent Windows check matched 98,304 targets, 480 summaries, 780 contrasts and 40 order rows.')

if __name__=='__main__':verify(raw())
