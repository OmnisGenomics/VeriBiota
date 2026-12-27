"""Exploratory evidence from instrumented repeats at the same launch step.

These are live elapsed times. Subtracting timed publication checks and waits
leaves timing calls and scheduling noise in the residual. Neither this residual
nor thread counters substitute for scored process CPU.
"""
from collections import defaultdict, Counter
from math import prod
from random import Random
from statistics import median
from zipfile import ZipFile
import csv
import json
from replay import ROOT, JOBS, SYSTEMS, CASES, out, rowcheck

GROUPS = ('all', 'small', 'midsize', 'large')


def sizegroup(n):
    return 'small' if n <= 16384 else 'midsize' if n <= 32768 else 'large'


def paired(rows, size):
    order, pre, pairs = rows[21]
    assert sorted(order) == [4, 5, 6, 7] and len(pairs) == 4
    small = size <= 16384
    assert (pre == 8 if small else pre in (0, 2))
    delay = rows[7][4][12]
    arms = dict(zip(order, pairs))
    for mode in (4, 5):
        assert len(arms[mode]) == 2
        if not small:
            rowcheck(arms[mode][0], size, pre == 2, False)
    for pos in ([0, 1] if small else [1]):
        a, b = arms[4][pos], arms[5][pos]
        for t in (a, b):
            rowcheck(t, size, True, None if size>32768 else False)
            assert t[12] == delay and t[8] >= t[14]
            assert t[6] >= t[9] and t[15] == 0
        yield a, b


def summarize(panel, group, events):
    wide, fused = zip(*events)
    def duration(t):
        return t[8]-t[14]
    def cost(sample):
        return sum(x[23] for x in sample)
    def diff(key):
        return median(key(b)-key(a) for a, b in events)/1000
    changes = [100*(duration(a)-duration(b))/duration(a) for a, b in events]
    assert cost(wide) > 0
    return dict(panel=panel, group=group, n=len(events),
        wide_residual_us=median(map(duration,wide))/1000,
        fused_residual_us=median(map(duration,fused))/1000,
        residual_reduction_pct=median(changes),
        residual_faster=sum(c>0 for c in changes),
        residual_change_us=diff(duration), wait_change_us=diff(lambda t:t[14]),
        span_change_us=diff(lambda t:t[8]), simulation_change_us=diff(lambda t:t[0]-t[1]),
        tail_change_us=diff(lambda t:t[1]), total_change_us=diff(lambda t:t[0]),
        counter_unit='thread CPU ns' if panel.startswith('Linux') else 'thread cycles',
        wide_worker_counter=cost(wide), fused_worker_counter=cost(fused),
        worker_counter_reduction_pct=100*(cost(wide)-cost(fused))/cost(wide),
        wide_parks=sum(t[24] for t in wide), fused_parks=sum(t[24] for t in fused))


def panel_data(w, system, panel):
    sizes, evidence, primary = {}, defaultdict(list), defaultdict(Counter)
    for j in JOBS:
        with ZipFile(ROOT/f'wave{w}/results-{system}-{j}.zip') as z:
            for r in map(json.loads, z.open(f'part-{j}.jsonl')):
                assert (r[12], r[0]) == (14+w, j)
                size, case = prod(r[1])*r[2], r[9]
                g = sizegroup(size)
                assert sizes.setdefault(case, g) == g
                for k, mode in [(4,'wide'),(5,'fused')]:
                    a = r[7][k]
                    data = {mode+'_ns':a[2], mode+'_total':a[0], mode+'_late':int(10*a[0]>=11*r[7][0][0]),
                            mode+'_lead':a[12], mode+'_n':1}
                    for sub in ('all', g, case):
                        primary[sub, j].update(data)
                take = r[18]%6 != 5 if size<=16384 else r[18]%4 == 0
                assert take == (r[21] is not None)
                if take:
                    evidence[case].extend(paired(r, size))
    assert len(sizes) == 28
    for case in CASES:
        assert len(evidence[case]) == (1600 if sizes[case]=='small' else 240)
        for j in JOBS:
            assert primary[case,j]['wide_n'] == primary[case,j]['fused_n'] == 96
    for g in GROUPS:
        evidence[g] = [x for c in CASES if g == 'all' or sizes[c] == g for x in evidence[c]]
    assert len(evidence['all']) == 14880
    return evidence, primary


def contrasts(panel, sub, data, draws):
    # Perturb job mix only. Every selected job carries the same cases in both arms.
    group = [data[sub,j] for j in JOBS]
    counts = [g['wide_n'] for g in group]
    assert min(counts)==max(counts)>0 and all(g['wide_n']==g['fused_n'] for g in group)
    d = [g['fused_late']-g['wide_late'] for g in group]
    pooled = sum(group,Counter())
    scale = 100/sum(counts)
    changes = sorted(sum(d[j] for j in draw) for draw in draws)
    wide, fused = pooled['wide_ns'], pooled['fused_ns']
    return dict(panel=panel,group=sub,calls=sum(counts),wide_late=pooled['wide_late'],
                fused_late=pooled['fused_late'],late_change_pp=scale*sum(d),
                low_pp=scale*changes[99],high_pp=scale*changes[3899],
                jobs_fewer_late=sum(v<0 for v in d),jobs_tied=sum(v==0 for v in d),
                wide_mean_lead=pooled['wide_lead']/sum(counts),fused_mean_lead=pooled['fused_lead']/sum(counts),
                elapsed_reduction_pct=100*(1-pooled['fused_total']/pooled['wide_total']),
                process_cpu_reduction_pct=100*(wide-fused)/wide if wide else '')


def main():
    matched, deltas = [], []
    with (ROOT/'workloads.csv').open(newline='',encoding='utf8') as f:
        late = {(r['panel'], int(r['case']), r['mode']):int(r['late']) for r in csv.DictReader(f)}
    for w in range(3):
        for k,system in enumerate(SYSTEMS):
            panel = ['Linux ','Windows '][k]+'ABC'[w]
            evidence, primary = panel_data(w,system,panel)
            rng=Random(62050+w*2+k)
            draws = [[rng.randrange(10) for _ in JOBS] for _ in range(4000)]
            for sub in (*GROUPS, *CASES):
                matched.append(summarize(panel, sub, evidence[sub]))
                change = contrasts(panel, sub, primary, draws)
                if type(sub) is int:
                    for m in ('Wide','Fused'):
                        assert change[m.lower()+'_late']==late[panel,sub,m]
                deltas.append(change)
    out('matched_groups',matched)
    out('primary_contrasts',deltas)
    print('Compared 89,280 pairs with matched launch steps and checked 168 primary contrasts.')


if __name__=='__main__':
    main()
