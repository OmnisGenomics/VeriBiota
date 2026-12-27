"""Build a standalone decision summary from the independently checked tables."""
import json,csv
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def csvrows(label):
    with (ROOT/(label+'.csv')).open(encoding='utf8', newline='') as f:
        return list(csv.DictReader(f))


def main():
    p=json.loads((ROOT/'primary.json').read_bytes())
    d=json.loads((ROOT/'diagnostics.json').read_bytes())
    paired=csvrows('jobsensitivity')
    assert len(paired)==336
    failed=[r for r in csvrows('initial_jobs') if r['conclusion']=='failure']
    text=['# VERIBIOTA-062 · Decision record','',
          'All 80 scored measurement jobs count. The three studies use separate denominators. '
          'Fused was selected before timing. We applied all thresholds to unrounded results.','',
          f'The first supplemental attempt lost {len(failed)} of 20 jobs to a background process check. '
          'We recorded the failure and repeated all 20 jobs with an additional thread-work check. '
          'The initial attempt appears separately in initial_jobs.csv and initial_partial.csv.','']
    arms=[('Frozen replication',p['panels'],p['cells'],28,p['totals']),
          ('New dimensions and expressions',d['extraPanels'],d['extraCells'],8,d['extraTotals']),
          ('Sustained execution and contention',d['stressPanels'],d['stress'],2,d['stressTotals'])]
    for label,panels,cells,n,totals in arms:
        rows=[r for r in panels if r['mode']=='Fused']
        scores=[r for r in cells if r['mode']=='Fused']
        assert len(scores)==n*len(rows)
        ok=sum(r['passed'] for r in rows)
        cpu=sum(r['cpu_pass'] for r in rows)
        assert ok==sum(c['passed'] for c in scores)
        assert all(100*r['cpu_ns']<=78*r['immediate_ns'] if r['cpu_pass']
                   else 100*r['cpu_ns']>78*r['immediate_ns'] for r in rows)
        result='PASS' if ok==len(scores) and cpu==len(rows) else 'HOLD'
        text.extend(['## '+label+' · '+result,'',
            f'Fused passed {ok} of {len(scores)} workload latency checks and {cpu} of {len(rows)} process CPU checks.','',
            '| Panel | Passed | Max median | Max p95 | CPU saved | Latency misses |',
            '| --- | ---: | ---: | ---: | ---: | --- |'])
        for r in rows:
            name=(r['panel']+' '+r.get('condition','')).strip()
            ids=', '.join(r['miss'].split()) or 'None'
            text.append(f"| {name} | {r['passed']}/{n} | {r['median']:.4f}% | {r['p95']:.4f}% | {r['saving']:.4f}% | {ids} |")
        worst=max(scores,key=lambda x:x['p95'])
        group=(worst['panel']+' '+worst.get('condition','')).strip()
        text.extend(['',f"The highest p95 was on {group}, ID {worst['case']}. Of {worst['n']:,} calls, "
            f"{worst['late']:,} reached 110% of solver time. "
            f"{worst['production']:,} crossed by simulation end, {worst['worker']:,} during remaining replay or wait "
            f"and {worst['handoff']:,} during final delivery.",'',
            f"Across all verified policies in this study, {totals['valid']:,} valid histories were accepted, "
            f"{totals['rejected']:,} injected faults were rejected and {totals['bitwise']:,} scalar values matched bit for bit.",''])
    text.extend(['## Sustained execution · Exploratory timing comparisons','',
        'The Solver repeat compares adjacent unverified blocks in both directions. '
        'The 64-call column uses the p95 of ratios of summed call times. '
        'Pooled overhead uses total elapsed time across all timed calls. These diagnostics leave the score unchanged.','',
        '| Panel | Load | ID | Paired p95 | Solver repeat p95 | 64-call p95 | Pooled overhead |',
        '| --- | --- | ---: | ---: | ---: | ---: | ---: |'])
    for r in d['stressContext']:
        if r['mode']=='Fused':
            text.append(f"| {r['panel']} | {r['condition']} | {r['case']} | {r['pair_p95']:.2f}% | "
                        f"{r['solver_repeat_p95']:.2f}% | {r['block_p95']:.2f}% | {r['pooled_wall_pct']:.2f}% |")
    text.extend(['','### Background process measurements','',
        'Each loaded group recorded positive scheduled thread work. Windows reports thread cycles and Linux reports thread CPU time. '
        'Wall time within bursts includes time lost to preemption. It measures elapsed time, so it can differ from process CPU.','',
        '| Panel | Load | Recorded CPU share | Time in bursts | Zero CPU readings |',
        '| --- | --- | ---: | ---: | ---: |'])
    for panel in ('Linux','Windows'):
        for cond in ('Worker','Producer'):
            g=[x for x in csvrows('loads') if x['condition']==cond and x['panel']==panel]
            assert len(g)==20 and all(int(x['thread_work'])>0 for x in g)
            share=lambda key:100*sum(int(x[key]) for x in g)/sum(int(x['competitor_wall_ns']) for x in g)
            zeros=sum(int(x['competitor_cpu_ns'])==0 for x in g)
            text.append(f"| {panel} | {cond} | {share('competitor_cpu_ns'):.2f}% | {share('burst_wall_ns'):.2f}% | {zeros}/20 |")
    text.extend(['','## Sensitivity on Windows · IDs 22 and 23','',
        'Each resample draws ten jobs with replacement, preserving all observations within a job. '
        'The interval describes variation in this set of machines. It does not predict performance on a new computer.','',
        '| Panel | ID | Recorded p95 | Leave-one-out passes | Resampled p95 range | Resampled passes |',
        '| --- | ---: | ---: | ---: | ---: | ---: |'])
    for r in paired:
        if r['mode']=='Fused' and r['case'] in ('22','23') and r['panel'].startswith('Windows'):
            text.append(f"| {r['panel']} | {r['case']} | {float(r['p95']):.3f}% | {r['omit_pass']}/10 | "
                        f"{float(r['boot_low']):.3f}–{float(r['boot_high']):.3f}% | {r['boot_pass']}/4,000 |")
    text.extend(['','## Scope of the decision','',
        'The original 28-case mix, the eight new inputs and the stress pair differ in size and timing. '
        'CPU savings compare sums against Immediate within the same study and condition. '
        'Contention includes scheduling stalls from a second process sharing a selected logical CPU. '
        'Its CPU consumption is recorded separately. The offered load is an artificial stressor. '
        'No production behavior has changed.',''])
    report='\n'.join(text)
    (ROOT/'SUMMARY.md').write_bytes(report.encode('utf8'))
    print(report)


if __name__=='__main__':main()
