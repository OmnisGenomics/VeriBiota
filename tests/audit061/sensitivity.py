"""Reference sensitivity of Fused relative to controls."""
import csv, json
from collections import defaultdict
from pathlib import Path
from zipfile import ZipFile
from replay import q,out,ratio,SYSTEMS
ROOT=Path(__file__).resolve().parent
def table(file):
    with (ROOT/file).open(encoding='utf8',newline='') as f:return list(csv.DictReader(f))
def solver():
    ref={(r['panel'],int(r['case'])):r for r in table('workloads.csv') if r['mode']=='Fused'}
    rows=[]
    for w in range(2):
        for os in SYSTEMS:
            panel=('Linux ' if os==SYSTEMS[0] else 'Windows ')+'AB'[w]
            cases=defaultdict(list)
            for j in range(10):
                with ZipFile(ROOT/f'wave{w}/results-{os}-{j}.zip') as z:
                    for x in map(json.loads,z.open(f'part-{j}.jsonl')):
                        a,b,_,spin,wide,fused=x[7][:6]
                        cases[x[9]].append((a[0],b[0],fused[0],spin[0],wide[0]))
            for case in range(28):
                g=cases[case];assert len(g)==960
                a,b,t,s,e=map(list,zip(*g))
                def p95(x,y):return q(ratio(u,v) for u,v in zip(x,y))
                base=p95(t,a)
                late=sum(10*u>=11*v for u,v in zip(t,a))
                both=sum(10*u>=11*max(v,w) for u,v,w in zip(t,a,b))
                cell=ref[panel,case]
                assert abs(base-float(cell['p95']))<1e-9 and late==int(cell['late']) and both==int(cell['late_vs_both'])
                counts=[sum(10*x[2]>=11*x[0] for x in g[i*96:i*96+96]) for i in range(10)]
                control=[sum(10*x[1]>=11*x[0] for x in g[i*96:i*96+96]) for i in range(10)]
                order=sorted(range(10),key=lambda i:(-counts[i],i))[:3]
                assert sum(counts)==late
                rows.append(dict(panel=panel,case=case,n=len(g),p95=base,late=late,late_both=both,
                        top_three=' '.join(map(str,order)),top_late=sum(counts[j] for j in order),
                        top_duplicate=sum(control[j] for j in order),duplicate_late=sum(control),
                        duplicate_ref_p95=p95(t,b),mean_ref_p95=p95([2*x for x in t],[u+v for u,v in zip(a,b)]),
                        duplicate_vs_solver_p95=p95(b,a),solver_vs_duplicate_p95=p95(a,b),
                        spin_p95=p95(s,a),wide_p95=p95(e,a)))
    out('solver_sensitivity',rows)


if __name__=='__main__':
    if not __debug__:raise RuntimeError("Enable assertions")
    solver()
    print("Reference sensitivity matches the primary Fused scores.")
