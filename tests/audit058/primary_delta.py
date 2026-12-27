"""VERIBIOTA-058 paired primary analysis. Run beside wave0/ and wave1/.

primary_delta.csv compares Pause minus Both in each panel, each workload and
their aggregates. Time deltas are medians of within-block differences divided
by that same block's solver time, in percentage points. Each column has its own
median. The late, production, worker and handoff fields count threshold crossings
at >=110% of solver time. Production is through the end of simulation. Worker is
the additional interval until both threads finish. Handoff covers the remainder.
Resolved counts late Both with timely Pause. Introduced is the opposite.
Rate deltas use late counts, with percentage points as units. CPU savings use
summed process CPU against Immediate, including the gap inside a small pair.
Larger savings deltas favor Pause, smaller timing or late-rate deltas favor Pause.
A pooled saving across operating systems is descriptive only.

primary_jobs.csv gives per-job counts and CPU in ns. Panel-level resampling
selects ten whole jobs with replacement, never splitting a pair and retaining
the same job multiplicities across all cases and both modes. All panels uses an
independent draw in each of the four panels. Low and high are the 100th and
3,900th ranked changes in 4,000 draws. These are descriptive sensitivity ranges,
without multiplicity adjustment. primary_gates.csv counts draws meeting each
gate and all three simultaneously. gate_pairs.csv counts joint gate changes.
For the All panels gate row, each gate must hold separately in every panel.
No reweighting enters the official results. Correctness is checked separately.
"""
import csv
import json
from collections import defaultdict
from fractions import Fraction
from pathlib import Path
from random import Random
from statistics import median
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parent
POLICIES = ('Both', 'Pause')
DRAWS = 4000
CASES = range(28)
JOBS = range(10)


def save(name, rows):
    with (ROOT / (name + '.csv')).open('w', newline='', encoding='utf8') as f:
        writer = csv.DictWriter(f, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)


def elapsed(row):
    end = row[0]
    produced = end - row[1]
    finished = min(end, max(produced, row[5] + row[8]))
    assert 0 < produced <= finished <= end
    return end, produced, finished


def read(w, system):
    data = defaultdict(list)
    for job in JOBS:
        with ZipFile(ROOT / f'wave{w}/results-{system}-{job}.zip') as archive:
            for line in archive.open(f'part-{job}.jsonl'):
                r = json.loads(line)
                case, v = r[9], r[7]
                rows = data[case, job]
                assert case in CASES and len(v) == 8
                assert (r[0], r[12], r[18]) == (job, w + 6, len(rows))
                assert v[0][0] > 0 and all(v[k][3] == 0 for k in (0, 2, 6, 7))
                rows.append((v[0][0], elapsed(v[6]), elapsed(v[7]), v[2][2], v[6][2], v[7][2]))
    assert len(data) == 280 and all(len(rows) == 96 for rows in data.values())
    return data


def stage(b, timing):
    end, prod, finish = timing
    return (1 if 10*prod >= 11*b else 2 if 10*finish >= 11*b else
            3 if 10*end >= 11*b else 0)


def job_stats(panel, case, j, rows):
    result = dict(panel=panel, case=case, job=j, n=len(rows),
                  immediate_ns=sum(x[3] for x in rows),
                  both_ns=sum(x[4] for x in rows), pause_ns=sum(x[5] for x in rows))
    changes = [(stage(r[0], r[1]), stage(r[0], r[2])) for r in rows]
    for code, label in enumerate(('both', 'pause')):
        counts = [sum(pair[code] == k for pair in changes) for k in range(4)]
        for name, count in zip(('timely', 'production', 'worker', 'handoff'), counts):
            result[label + '_' + name] = count
        result[label + '_late'] = sum(counts[1:])
    result['resolved'] = sum(x > 0 and y == 0 for x, y in changes)
    result['introduced'] = sum(x == 0 and y > 0 for x, y in changes)
    return result


def draw_jobs(seed):
    rng = Random(seed)
    return [tuple(rng.randrange(10) for _ in JOBS) for i in range(DRAWS)]


def limit_mask(data, case, policy, draws, cut):
    """Each exact 960-observation boundary uses only counts and nearest ratios.

    For the median, the only ambiguous split has 480 values >= 1.05. For p95
    it has 48 >= 1.10. At these splits interpolate the largest value strictly
    below the limit and the smallest value at or above it. The p95 position is
    911.05 in zero-based ascending order. Draws duplicate all 96 values per job.
    """
    upper_count, upper_pct = {5: (480, 50), 10: (48, 5)}[cut]
    counts, lower, upper = [], [], []
    for j in JOBS:
        pairs = [(r[policy][0], r[0]) for r in data[case, j]]
        below = [Fraction(t, b) for t, b in pairs if 100*t < (100+cut)*b]
        above = [Fraction(t, b) for t, b in pairs if 100*t >= (100+cut)*b]
        counts.append(len(above))
        lower.append(max(below, default=None))
        upper.append(min(above, default=None))
    if max(counts)*10 < upper_count:
        return [True]*len(draws)
    if min(counts)*10 > upper_count:
        return [False]*len(draws)
    result = []
    for draw in draws:
        n = sum(counts[j] for j in draw)
        if n != upper_count:
            result.append(n < upper_count)
        else:
            lo = max(lower[j] for j in draw if lower[j] is not None)
            hi = min(upper[j] for j in draw if upper[j] is not None)
            result.append((100-upper_pct)*lo + upper_pct*hi < 100 + cut)
    return result


def check_limits():
    # An exact equality at the cutoff fails, including interpolated equality.
    draws = [tuple(JOBS), (0,)*10, (9,)*10]
    for cut, n, lo, hi in [(5, 480, 104, 106), (10, 48, 109, 129)]:
        for d in (-1, 0, 1):
            data = {(0, j): [(100, (hi+d if j*96+i < n else lo,)) for i in range(96)] for j in JOBS}
            assert limit_mask(data, 0, 1, draws, cut) == [d < 0, False, True]


def gates(data, stats, draws):
    per_mode = {}
    for ix, name in enumerate(POLICIES, start=1):
        budget = [100*r[name.lower()+'_ns']-78*r['immediate_ns'] for r in stats]
        cpu = [sum(budget[j] for j in draw) <= 0 for draw in draws]
        masks = []
        for cut in (5, 10):
            cells = [limit_mask(data, c, ix, draws, cut) for c in CASES]
            masks.append([all(group) for group in zip(*cells)])
        med, tail = masks
        joint = [a and b and c for a,b,c in zip(med, tail, cpu)]
        per_mode[name] = dict(median=med, p95=tail, cpu=cpu, joint=joint)
    return per_mode


def summarize(label, c, raw, groups, indices):
    n = len(raw)
    assert n == sum(g['n'] for g in groups)
    z = dict(panel=label, case=c, n=n)
    for k in groups[0]:
        if k in ('panel','case','job','n'): continue
        z[k] = sum(r[k] for r in groups)
    assert z['immediate_ns'] > 0
    for m in ('both','pause'):
        z[m+'_saving'] = 100*(z['immediate_ns']-z[m+'_ns'])/z['immediate_ns']
    z['saving_delta'] = 100*(z['both_ns']-z['pause_ns'])/z['immediate_ns']
    for stage_name in ('late','production','worker','handoff'):
        k = 'rate_delta' if stage_name=='late' else stage_name+'_rate_delta'
        z[k] = 100*(z['pause_'+stage_name]-z['both_'+stage_name])/n
    assert z['pause_late']-z['both_late'] == z['introduced']-z['resolved']
    assert n % len(groups) == 0 and all(r['n'] == groups[0]['n'] for r in groups)
    total, prod, tail = [], [], []
    for base, l, r, *_ in raw:
        total.append(100*(r[0]-l[0])/base)
        prod.append(100*(r[1]-l[1])/base)
        tail.append(100*((r[0]-r[1])-(l[0]-l[1]))/base)
    z.update(total_delta=median(total), production_delta=median(prod), tail_delta=median(tail))
    jobs = [(r['pause_late']-r['both_late'],r['both_ns']-r['pause_ns'],r['immediate_ns']) for r in groups]
    z['jobs_fewer_late'] = sum(a < 0 for a,_,_ in jobs)
    z['jobs_more_late'] = sum(a > 0 for a,_,_ in jobs)
    z['jobs'] = len(jobs)
    rates, savings = [], []
    for draw in indices:
        miss = saved = ref = 0
        for j in draw:
            d,a,b = jobs[j]
            miss += d
            saved += a
            ref += b
        rates.append(100*miss/n)
        if ref:
            savings.append(100*saved/ref)
    rates.sort(); savings.sort()
    assert len(rates) == DRAWS
    z.update(low=rates[99], high=rates[3899],
             saving_low=savings[99] if len(savings)==DRAWS else None,
             saving_high=savings[3899] if len(savings)==DRAWS else None)
    return z


def rollup(stats):
    return [dict(n=sum(y['n'] for y in g), **{key:sum(y[key] for y in g) for key in list(g[0])[4:]})
            for g in zip(*stats)]


def main():
    if not __debug__:raise RuntimeError('Enable assertions')
    check_limits()
    panel_data, panel_jobs, plans, results = {}, {}, {}, {}
    job_rows=[]; deltas=[]; gate_rows=[]; paired=[]
    for w in (0,1):
        for system,name in [('ubuntu-24.04','Linux'),('windows-2022','Windows')]:
            label = name + ' ' + 'AB'[w]
            data = panel_data[label] = read(w,system)
            stats = {c:[job_stats(label,c,j,data[c,j]) for j in JOBS] for c in CASES}
            job_rows.extend(g for v in stats.values() for g in v)
            stats['all'] = rollup(list(stats.values()))
            panel_jobs[label] = stats
            plans[label] = draw_jobs(58000+len(plans))
            results[label] = gates(data,stats['all'],plans[label])
    all_panels = list(plans)
    plans['All panels'] = [tuple(10*i+j for i,p in enumerate(all_panels) for j in plans[p][k]) for k in range(DRAWS)]
    results['All panels'] = {m:{field:[all(bits) for bits in zip(*(results[p][m][field] for p in all_panels))]
                         for field in ('median','p95','cpu','joint')} for m in POLICIES}
    for label, draws in plans.items():
        source = all_panels if label=='All panels' else [label]
        for c in ['all',*CASES]:
            cases = CASES if c=='all' else [c]
            raw = [r for p in source for j in JOBS for k in cases for r in panel_data[p][k,j]]
            groups = [r for p in source for r in panel_jobs[p][c]]
            z = summarize(label,c,raw,groups,draws)
            deltas.append(z)
            if c=='all':print('PRIMARY DELTA', label, z, flush=True)
        for mode in POLICIES:
            gate_rows.append(dict(panel=label, mode=mode, draws=DRAWS, **{k:sum(v) for k,v in results[label][mode].items()}))
        a,b = [results[label][m]['joint'] for m in POLICIES]
        wins = sum(x and y for x,y in zip(a,b))
        paired.append(dict(panel=label, draws=DRAWS, both_pass=wins, both_policy_only=sum(a)-wins,
                           pause_only=sum(b)-wins, neither=DRAWS-sum(a)-sum(b)+wins))
        print('GATE PAIRS',paired[-1],flush=True)
    assert len(deltas)==145 and len(job_rows)==1120 and len(gate_rows)==10
    save('primary_delta', deltas)
    save('primary_jobs', job_rows)
    save('primary_gates', gate_rows)
    save('gate_pairs', paired)


if __name__=='__main__':main()
