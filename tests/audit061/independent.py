"""Score the 40 frozen VERIBIOTA-061 qualification archives independently.

Run python independent.py --compare after replay.py, or omit --compare to
reconstruct scores from only wave{0,1}/results-*.zip. Python 3.11+.
"""
import argparse
from collections import defaultdict, deque
import csv
from functools import cmp_to_key
from hashlib import sha256
import json
from math import prod
from pathlib import Path
from statistics import median_low
from zipfile import ZipFile

if not __debug__:
    raise RuntimeError("Assertions must be enabled")

ROOT = Path(__file__).resolve().parent
NAMES = ("Solver", "Duplicate", "Immediate", "Spin", "Wide", "Fused", "Both", "FusedBoth")
CASES, JOBS = range(28), range(10)
SMALL, WIDE = 16_384, 32_768
# SHA-256 of the 055 fixtures' [shape, fields, producer, replay] arrays in ID order.
FROZEN = 'a721546f03a2c5117a005141ce79c75d774f817a31d060242849c963b332440c'


def schedule(wave, shard, sites, fields):
    """Rebuild the original Rust orders from the wave-specific seed."""
    seed = 55001 + 99991 * wave + 101 * shard + sites + fields

    def permutation():
        nonlocal seed
        result = list(range(8))
        for i in range(7, 0, -1):
            seed = (6364136223846793005 * seed + 1) % (1 << 64)
            j = (seed >> 32) % (i + 1)
            result[i], result[j] = result[j], result[i]
        return result

    width = 2 if sites * fields <= SMALL else 1
    for cycle in range(12 // width):
        labels = permutation()
        for offset in permutation():
            order = [labels[(offset + x) % 8] for x in (0, 1, 7, 2, 6, 3, 5, 4)]
            for _ in range(width):
                yield cycle, order


class Policy:
    """Reconstruct launch state and distinct paths for one policy in one job and case."""

    def __init__(self, mode, values, expected_hits=0):
        self.hits = expected_hits if mode in (5, 7) else 0
        self.active = mode >= 2
        self.adaptive = mode >= 3 and values > SMALL
        self.ready = values <= SMALL and mode in (6, 7)
        self.cap = 10 if SMALL < values <= WIDE and mode in (6, 7) else 12
        self.parts = 1 if values <= WIDE else 2 if values <= 65536 else 4
        self.max_parks = 31 * self.parts if mode >= 4 and values > WIDE else 0
        self.values = values
        self.guard = self.strikes = self.lead = 0
        self.slack = deque(maxlen=3)
        self.paths = set()

    def effective(self):
        return max(0, self.lead - int(self.guard > 0))

    def check(self, r, i):
        assert len(r) == 25 and all(type(x) is int and x >= 0 for x in r)
        elapsed, tail, cpu, status, pubs, receipt, scheduled, checked, span, work = r[:10]
        launch, published, lead, sent, wait, probe, end, nxt, attempts, gap = r[10:20]
        production = elapsed - tail
        assert production > 0 and status == 0 and work <= scheduled
        assert r[22:24] == [0, self.hits] and r[24] <= self.max_parks
        assert sent == self.active and launch <= production and lead == self.effective()
        assert pubs == (33 * self.parts if self.active else 0)
        assert checked == (33 * self.values if self.active else 0)
        assert published == ((lead + 1) * self.parts if lead else 0)
        if self.active:
            assert launch <= receipt + 200 and receipt + span <= elapsed + 200
        else:
            assert launch == receipt == span == 0
        followup = i % 2 and self.values <= SMALL
        assert gap <= cpu and (followup or not gap)
        if self.ready and followup:
            assert 1 <= attempts <= 1025
        else:
            assert attempts == 0
        if self.active:
            self.paths.add((lead, probe, self.ready and bool(followup)))
        if not self.adaptive:
            assert wait == probe == end == nxt == r[20] == r[21] == 0
            return
        assert production <= end <= elapsed and wait <= span
        assert probe == int(i < 3 or i % 8 == 0)
        if probe:
            busy = max(0, end - launch - wait)
            self.slack.append(32 * max(0, production - busy) // production)
            self.lead = min(self.cap, median_low(self.slack))
        else:
            assert wait == 0
        overhang = end - production
        self.strikes = self.strikes + 1 if 40 * overhang > production else 0
        if self.strikes == 2:
            self.lead = max(0, self.lead - 1)
            self.strikes = 0
        self.guard = 4 if 80 * overhang > production else max(0, self.guard - 1)
        assert r[20:22] == [self.lead, self.guard] and nxt == self.effective()

    def audit(self, fields):
        leads = {(lead, ready) for lead, _, ready in self.paths}
        return 33 * self.values * len(leads), 11 * fields * len(self.paths)


def score(pairs):
    """Sort, interpolate, and compare to strict limits by integer cross-products."""
    ordered = sorted(pairs, key=cmp_to_key(lambda x, y: x[0]*y[1] - y[0]*x[1]))
    assert len(ordered) == 960

    def quantile(pc, limit):
        lower, weight = divmod(pc * (len(ordered) - 1), 100)
        (a, b), (c, d) = ordered[lower:lower+2]
        excess = (100 - weight) * (a - b) * d + weight * (c - d) * b
        return excess / (b*d), excess < limit * b * d

    center, ok_center = quantile(50, 5)
    tail, ok_tail = quantile(95, 10)
    return center, tail, int(ok_center and ok_tail)


# Number of volume or plane evaluations per stage, including both
# reactions on IDs 4, 5 and 6. This fixed list is independent of the
# primary decoder's live shape and volume-cutoff calculation.
EVALS = (1,16,17,23,50,60,64,32,1,32,16,16,16,16,18,21,
         22,26,18,21,25,30,1,1,15,19,27,26)


def read_job(wave, system, shard, signatures):
    path = ROOT / f"wave{wave}/results-{system}-{shard}.zip"
    wave += 12
    with ZipFile(path) as archive:
        expected = ['oracle.json', f'part-{shard}.jsonl']
        if system.startswith('windows'):
            expected.append(f'probe-{shard}.jsonl')
        assert sorted(archive.namelist()) == expected
        records = archive.read(f"part-{shard}.jsonl").splitlines()
    assert len(records) == 96 * len(CASES)
    for slot in CASES:
        case = (slot + shard + 11 * wave) % len(CASES)
        samples = []
        for i, line in enumerate(records[96*slot:96*(slot+1)]):
            r = json.loads(line)
            assert len(r) == 22 and len(r[7]) == 8
            assert (r[0], r[9], r[12], r[18]) == (shard, case, wave, i)
            assert r[11] == 0 and r[19] == [0, 0]
            signature = [r[1], r[2], r[4], r[10]]
            assert signatures.setdefault(case, signature) == signature
            if i == 0:
                sites, fields = prod(r[1]), r[2]
                policies = [Policy(k, sites * fields, 64 * EVALS[case]) for k in range(8)]
                orders = schedule(wave, shard, sites, fields)
                exact, rejected = r[16:18]
                assert len(exact) == len(rejected) == 8
            assert (r[5], r[6]) == next(orders)
            assert r[16:18] == [exact, rejected]
            for k, a in enumerate(r[7]):
                policies[k].check(a, i)
            samples.append(r[7])
        assert next(orders, None) is None
        for k, policy in enumerate(policies):
            assert policy.audit(fields) == (exact[k], rejected[k])
        yield case, samples, exact, rejected


def panel(wave, system, signatures, coverage=None):
    label = ("Linux " if system.startswith("ubuntu") else "Windows ") + "AB"[wave]
    cells = defaultdict(list)
    costs = [[0] * len(JOBS) for _ in NAMES]
    scalars, faults = [0] * 8, [0] * 8
    for j in JOBS:
        for case, samples, exact, rejected in read_job(wave, system, j, signatures):
            if coverage is not None:
                coverage[case][0] += len(samples)
                coverage[case][1] += sum(x[5][23] for x in samples)
                coverage[case][2] += sum(x[7][23] for x in samples)
            for k in range(8):
                scalars[k] += exact[k]
                faults[k] += rejected[k]
                for block in samples:
                    a = block[k]
                    costs[k][j] += a[2]
                    cells[k, case].append((a[0], block[0][0], a[0]-a[1], a[5]+a[8], block[1][0]))
    details, summary = [], []
    for k, name in enumerate(NAMES):
        current = []
        for case in CASES:
            points = cells[k, case]
            median, p95, passed = score([(a, b) for a, b, *_ in points])
            late = sum(10*a >= 11*b for a, b, *_ in points)
            production = sum(10*p >= 11*b for _, b, p, _, _ in points)
            worker = sum(10*p < 11*b <= 10*min(a, w) for a, b, p, w, _ in points)
            dual = sum(10*a >= 11*max(b, d) for a, b, _, _, d in points)
            current.append(dict(panel=label, mode=name, case=case, n=len(points),
                                median=median, p95=p95, passed=passed, late=late,
                                production=production, worker=worker, handoff=late-production-worker,
                                late_vs_both=dual))
        details.extend(current)
        ref, used = sum(costs[2]), sum(costs[k])
        assert min(costs[2]) > 0
        missed = [r["case"] for r in current if not r["passed"]]
        summary.append(dict(panel=label, mode=name, passed=28-len(missed),
                            miss=" ".join(map(str, missed)), median=max(r["median"] for r in current),
                            p95=max(r["p95"] for r in current), cpu_ns=used, immediate_ns=ref,
                            saving=100*(ref-used)/ref, cpu_pass=int(100*used <= 78*ref),
                            jobs=sum(100*x <= 78*y for x, y in zip(costs[k], costs[2])),
                            valid=sum(r["n"] for r in current) if k >= 2 else 0,
                            rejected=faults[k], bitwise=scalars[k]))
    return details, summary


def write(name, rows):
    with (ROOT / name).open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=rows[0])
        writer.writeheader()
        writer.writerows(rows)


def compare(details, summary, fusion):
    """Keep comparison files out of all score computations."""
    def check(rows, filename, keys, fields):
        def index(row):
            return tuple(str(row[k]) for k in keys)
        with (ROOT / filename).open(newline="", encoding="utf-8") as f:
            source = list(csv.DictReader(f))
        pending = {index(r): r for r in source}
        assert len(rows) == len(source) == len(pending)
        for row in rows:
            found = pending.pop(index(row))
            for key in fields:
                value = float(found[key]) if isinstance(row[key], float) else found[key]
                expected = row[key] if isinstance(row[key], float) else str(row[key])
                assert value == expected, (filename, index(row), key, value, expected)
        assert not pending

    ids = ("panel", "mode")
    audit = ("valid", "rejected", "bitwise")
    check(details, "workloads.csv", ids+("case",), details[0].keys())
    check(summary, "panels.csv", ids, summary[0].keys()-set(audit))
    check([r for r in summary if r["mode"] in NAMES[2:]], "audits.csv", ids, audit)
    check(fusion, "fusion.csv", ("case",), fusion[0].keys())
    print("Independent check matched 896 cells, 32 CPU summaries, 24 audit rows and 28 fusion counters.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compare", action="store_true", help="compare replay.py output")
    options = parser.parse_args()
    assert score([(105, 100)] * 960)[2] == 0
    assert score([(100, 100)] * 900 + [(110, 100)] * 60)[2] == 0
    assert score([(104, 100)] * 900 + [(109, 100)] * 60)[2] == 1
    # Interpolation exactly on either strict limit must also fail.
    for n, lo, hi in [(480, 104, 106), (48, 109, 129)]:
        for d in (-1, 0, 1):
            samples = [(100, 100)] * (959-n) + [(lo, 100)] + [(hi+d, 100)] * n
            assert score(samples)[2] == int(d < 0)
    signatures, details, summary = {}, [], []
    coverage = [[0,0,0] for _ in CASES]
    for wave in (0, 1):
        for system in ("ubuntu-24.04", "windows-2022"):
            cases, totals = panel(wave, system, signatures, coverage)
            details.extend(cases)
            summary.extend(totals)
    payload = json.dumps([signatures[c] for c in CASES], separators=(",", ":")).encode("ascii")
    assert sha256(payload).hexdigest() == FROZEN
    assert len(details) == 896 and len(summary) == 32
    assert len([r for r in details if r['mode'] == 'Fused']) == 112
    assert sum(r["valid"] for r in summary) == 645120
    assert sum(r["valid"] for r in summary if r['mode'] == 'Fused') == 107520
    fusion = []
    for c, (calls, active, other) in enumerate(coverage):
        assert calls == 3840 and active == other == calls * 64 * EVALS[c]
        rates = (1, 2)[4 <= c <= 6]
        fusion.append(dict(case=c, rates=rates, fused_rates=rates, per_run=64*EVALS[c],
                           calls=calls, hits=active, covered=1))
    write("crosscheck_cases.csv", details)
    write("crosscheck.csv", summary)
    if options.compare:
        compare(details, summary, fusion)


if __name__ == "__main__":
    main()
