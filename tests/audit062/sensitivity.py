"""Solver references and whole-job sensitivity for VERIBIOTA-062.

Recompute each p95 from paired call/solver ratios. A selected job contributes
all 96 blocks per workload, including both positions in each small-case pair.
Use the same draws as cpu_breakdown.py and matched.py in each panel. This is
a sensitivity analysis of the strict p95 criterion only.
"""
import csv
import json
from collections import defaultdict
from fractions import Fraction
from random import Random
from zipfile import ZipFile

from replay import CASES, JOBS, ROOT, SYSTEMS, out, q, ratio


def table(file):
    with (ROOT/file).open(encoding='utf8', newline='') as f:
        return list(csv.DictReader(f))


def resamples(seed):
    rng = Random(seed)
    for _ in range(4000):
        selection = [rng.randrange(10) for _ in JOBS]
        yield tuple(selection.count(j) for j in JOBS)


def p95_lookup(groups):
    """Sort exact ratios once, then select two order statistics by job weight.

    A descending scan reaches the desired percentile from the short tail.
    Repetitions of a job repeat every observation in that job. The 5th
    percentile from this end is the ordinary linearly interpolated p95.
    """
    assert len(groups) == 10 and all(len(g) == 96 for g in groups)
    ranked = sorted(((Fraction(100*(t-b), b), j)
                     for j, group in enumerate(groups) for t, b in group), reverse=True)
    by_job = [j for _, j in ranked]
    cache = {}

    def lookup(weights):
        i, k = divmod(5*(96*sum(weights)-1), 100)
        # i and i+1 are zero-based descending ranks. Zero-weight jobs
        # contribute no rows, even if they lie between the two endpoints.
        left = None
        seen = 0
        for pos, job in enumerate(by_job):
            seen += weights[job]
            if seen > i:
                if left is None:
                    left = pos
                if seen > i+1:
                    key = left, pos, k
                    if key not in cache:
                        interpolant = ((100-k)*ranked[left][0] + k*ranked[pos][0])/100
                        cache[key] = float(interpolant), int(interpolant < 10)
                    return cache[key]
        raise AssertionError("Invalid job weights")

    return lookup


def job_row(panel, mode, case, times, draws, score, omissions):
    groups = [times[j*96:(j+1)*96] for j in JOBS]
    lookup = p95_lookup(groups)
    p95, _ = lookup([1]*10)
    assert len(times) == 960 and p95 == float(score['p95'])
    leave_one = []
    for j in JOBS:
        value, passed = lookup([int(k != j) for k in JOBS])
        assert abs(value-omissions[panel, mode, case, j]) < 1e-9
        leave_one.append((value, passed))
    bounds, passed = zip(*leave_one)
    sampled, passes = zip(*(lookup(weights) for weights in draws))
    ordered = sorted(sampled)
    # 1-based order statistics 100 and 3900, as in the process CPU ranges.
    assert len(draws) == 4000
    return dict(panel=panel, mode=mode, case=case, n=len(times), p95=p95,
                omit_n=len(leave_one), omit_pass=sum(passed), omit_low=min(bounds),
                omit_high=max(bounds), draws=len(draws), boot_pass=sum(passes),
                boot_share=sum(passes)/len(draws), boot_low=ordered[99], boot_high=ordered[3899])


def solver():
    ref = {(r['panel'], r['mode'], int(r['case'])): r for r in table('workloads.csv')}
    omissions = {(r['panel'], r['mode'], int(r['case']), int(r['job'])): float(r['omit_p95'])
                 for r in table('jobs.csv')}
    assert len(ref) == 1344 and len(omissions) == 3360
    rows, sensitivity = [], []
    for w in range(3):
        for system_index, system in enumerate(SYSTEMS):
            panel = ('Linux ' if system_index == 0 else 'Windows ')+'ABC'[w]
            draws = list(resamples(62050+2*w+system_index))
            cases = defaultdict(list)
            for j in JOBS:
                with ZipFile(ROOT/f'wave{w}/results-{system}-{j}.zip') as z:
                    for x in map(json.loads, z.open(f'part-{j}.jsonl')):
                        assert (x[0], x[12], x[18]) == (j, 14+w, len(cases[x[9]]) % 96)
                        a, b, _, spin, wide, fused = x[7][:6]
                        cases[x[9]].append((a[0], b[0], fused[0], spin[0], wide[0]))
                assert all(len(cases[c]) == 96*(j+1) for c in CASES)
            for case in CASES:
                g = cases[case]
                assert len(g) == 960
                a, b, t, s, e = map(list, zip(*g))
                for mode, times in [('Fused', t), ('Wide', e)]:
                    sensitivity.append(job_row(panel, mode, case, list(zip(times, a)), draws,
                                               ref[panel, mode, case], omissions))

                def p95(x, y):
                    return q(ratio(u, v) for u, v in zip(x, y))

                base = p95(t, a)
                late = sum(10*u >= 11*v for u, v in zip(t, a))
                both = sum(10*u >= 11*max(v,w) for u,v,w in zip(t,a,b))
                cell = ref[panel,'Fused',case]
                assert abs(base-float(cell['p95'])) < 1e-9 and late == int(cell['late'])
                assert both == int(cell['late_vs_both'])
                counts = [sum(10*x[2] >= 11*x[0] for x in g[i*96:i*96+96]) for i in JOBS]
                control = [sum(10*x[1] >= 11*x[0] for x in g[i*96:i*96+96]) for i in JOBS]
                order = sorted(JOBS, key=lambda i:(-counts[i],i))[:3]
                assert sum(counts) == late
                rows.append(dict(panel=panel, case=case, n=len(g), p95=base, late=late, late_both=both,
                        top_three=' '.join(map(str,order)), top_late=sum(counts[j] for j in order),
                        top_duplicate=sum(control[j] for j in order), duplicate_late=sum(control),
                        duplicate_ref_p95=p95(t,b), mean_ref_p95=p95([2*x for x in t],[u+v for u,v in zip(a,b)]),
                        duplicate_vs_solver_p95=p95(b,a), solver_vs_duplicate_p95=p95(a,b),
                        spin_p95=p95(s,a), wide_p95=p95(e,a)))
    assert len(rows) == 168 and len(sensitivity) == 336
    out('solver_sensitivity', rows)
    out('jobsensitivity', sensitivity)


if __name__ == '__main__':
    if not __debug__:
        raise RuntimeError("Enable assertions")
    solver()
    print("Validated solver references, 3,360 single-job omissions and 336 whole-job p95 summaries.")
