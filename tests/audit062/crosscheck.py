"""Independently check the VERIBIOTA-062 transfer and stress experiments.

Run python -B crosscheck.py beside the study directory and the five CSVs.
Only Python's standard library is needed. Includes every job and timed call.
"""
from collections import Counter, defaultdict
import csv
from fractions import Fraction
from functools import cmp_to_key
from hashlib import sha256
import json
from math import isclose
from pathlib import Path
from statistics import median_low
from zipfile import ZipFile

if not __debug__:
    raise RuntimeError("Enable assertions before running the checks")

ROOT = Path(__file__).resolve().parent
ORACLE = "eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6"
# Computed before scoring by independently applying the equations and reflected
# stencil for 32 steps. Each pair hashes the field-major and frame-major
# binary64 histories, respectively. Compact JSON object keyed by numeric ID.
SIGNATURES = "3faa9d5d0cf855bccf09a74916646c671b0b6f70addf8da0efc8f089c3b42247"
# (z, y, x, fields, fused evaluations per history)
EXTRA = {28: (11, 9, 17, 2, 64), 29: (13, 15, 19, 3, 1664),
         30: (16, 19, 29, 2, 1024), 31: (17, 21, 23, 3, 1088),
         32: (19, 25, 31, 3, 2432), 33: (23, 27, 29, 4, 2944),
         34: (18, 21, 27, 3, 1152), 35: (21, 29, 31, 2, 0)}
STRESS = {22: 3465, 23: 2340}
NAMES = "Solver Duplicate Immediate Spin Wide Fused Both FusedBoth".split()
CONDITIONS = ("Quiet", "Worker", "Producer")
JOBS = range(10)


def orders(seed, cycles, modes):
    def mix(items):
        nonlocal seed
        out = list(items)
        for i in range(len(out) - 1, 0, -1):
            seed = (seed * 6364136223846793005 + 1) % 2**64
            j = (seed >> 32) % (i + 1)
            out[j], out[i] = out[i], out[j]
        return out

    width = len(modes)
    pattern = (0, 1, -1, 2, -2, 3, -3, 4)[:width]
    for cycle in range(cycles):
        labels = mix(modes)
        for pos, offset in enumerate(mix(range(width))):
            yield cycle, cycle * width + pos, [labels[(offset + i) % width] for i in pattern]


def check_transfer(rows, mode, size, fields, hits):
    """Replay scheduling decisions, including the probe and margin state."""
    active = mode >= 2
    paired = size <= 16384
    parts = 1 if size <= 32768 else 2 if size <= 65536 else 4
    cap = 10 if mode >= 6 and size <= 32768 else 12
    lead = guard = strikes = 0
    history, paths = [], set()
    for i, r in enumerate(rows):
        assert len(r) == 25 and all(type(x) is int and x >= 0 for x in r)
        t, tail, cpu, status, pubs, receipt, scheduled, checked, span, work = r[:10]
        launch, published, actual, sent, wait, probe, end, following, attempts, gap = r[10:20]
        production = t - tail
        assert production > 0 and status == 0 and work <= scheduled
        assert sent == active and launch <= production and actual == max(0, lead - (guard > 0))
        assert checked == 33 * size * active and pubs == 33 * parts * active
        assert published == (parts * (actual + 1) if actual else 0)
        assert r[22] == 0 and r[23] == (hits if mode in (5, 7) else 0)
        assert r[24] <= (31 * parts if mode >= 4 and parts > 1 else 0)
        followup = paired and i % 2 == 1
        ready = followup and mode in (6, 7)
        assert (1 <= attempts <= 1025) if ready else attempts == 0
        assert gap <= cpu and (followup or gap == 0)
        if active:
            assert launch <= receipt + 200 and receipt + span <= t + 200
            paths.add((actual, probe, ready))
        else:
            assert launch == receipt == span == 0
        if paired or mode < 3:
            assert wait == probe == end == following == r[20] == r[21] == 0
            continue
        assert production <= end <= t and wait <= span
        assert probe == (i < 3 or i % 8 == 0)
        if probe:
            busy = max(0, end - launch - wait)
            history.append(32 * max(0, production - busy) // production)
            lead = min(cap, median_low(history[-3:]))
        else:
            assert wait == 0
        overhang = end - production
        strikes = strikes + 1 if 40 * overhang > production else 0
        if strikes == 2:
            strikes, lead = 0, max(lead - 1, 0)
        guard = 4 if 80 * overhang > production else max(0, guard - 1)
        assert r[20:22] == [lead, guard] and following == max(0, lead - (guard > 0))
    distinct = {(step, ready) for step, _, ready in paths}
    return 33 * size * len(distinct), 11 * fields * len(paths)


def quantile(ordered, pct):
    lo, w = divmod((len(ordered) - 1) * pct, 100)
    a, b = ordered[lo]
    c, d = ordered[lo + 1]
    return Fraction((100 - w) * (a - b), b) + Fraction(w * (c - d), d)


def ordered_ratios(pairs):
    # Integer cross products order ratios exactly, including ties at a gate.
    return sorted(pairs, key=cmp_to_key(lambda x, y: x[0] * y[1] - x[1] * y[0]))


class Samples:
    def __init__(self):
        self.ratios = []
        self.early = []
        self.late = []
        self.phases = Counter()

    def append(self, baseline, total, tail, worker_end, block=None):
        pair = (total, baseline)
        self.ratios.append(pair)
        if block is not None:
            if block < 16:
                self.early.append(pair)
            elif block >= 48:
                self.late.append(pair)
        limit = 11 * baseline
        if 10 * total >= limit:
            phase = "production" if 10 * (total - tail) >= limit else (
                "worker" if 10 * worker_end >= limit else "handoff")
            self.phases[phase] += 1

    def score(self, stress):
        assert len(self.ratios) == (40960 if stress else 960)
        ordered = ordered_ratios(self.ratios)
        med, p95 = quantile(ordered, 50), quantile(ordered, 95)
        result = dict(n=len(ordered), median=float(med), p95=float(p95),
                      passed=int(med < 5 and p95 < 10), late=sum(self.phases.values()),
                      production=self.phases["production"], worker=self.phases["worker"],
                      handoff=self.phases["handoff"])
        if stress:
            assert len(self.early) == len(self.late) == 10240
            result.update(early_p95=float(quantile(ordered_ratios(self.early), 95)),
                          late_p95=float(quantile(ordered_ratios(self.late), 95)))
        return result


class Study:
    def __init__(self):
        self.cells = defaultdict(Samples)
        self.cpu = Counter()
        self.outer = Counter()
        self.load = Counter()
        self.audits = defaultdict(Counter)

    def transfer(self, records, j, host, signatures):
        rows = map(json.loads, records)
        backends = set()
        for slot in range(8):
            case = 28 + (slot + j + 17 * 11) % 8
            z, y, x, fields, hits = EXTRA[case]
            n = z * y * x
            paired = n * fields <= 16384
            seed = 55001 + 99991 * 17 + 101 * j + n + fields
            samples = []
            for cycle, _, order in orders(seed, 6 if paired else 12, range(8)):
                for _ in range(2 if paired else 1):
                    r = next(rows)
                    assert len(r) == 22 and len(r[7]) == 8
                    assert r[0:3] == [j, [z, y, x], fields] and (r[5], r[6]) == (cycle, order)
                    assert [r[8], *r[13:16]] == host and (r[9], r[11], r[12]) == (case, 0, 17)
                    assert r[18:] == [len(samples), [0, 0], None, None]
                    backends.add(r[3])
                    sig = [r[4], r[10]]
                    assert signatures.setdefault(case, sig) == sig
                    if not samples:
                        exact, faults = r[16:18]
                        assert len(exact) == len(faults) == 8
                    assert r[16:18] == [exact, faults]
                    samples.append(r[7])
            assert len(samples) == 96
            for mode, calls in enumerate(zip(*samples)):
                counts = check_transfer(calls, mode, n * fields, fields, hits)
                assert counts == (exact[mode], faults[mode]), (j, case, mode, counts)
                self.cpu["Transfer", case, mode, j] = sum(r[2] for r in calls)
                if mode >= 2:
                    self.audits["Transfer", mode].update(valid=96, bitwise=counts[0], rejected=counts[1])
                if mode in (4, 5):
                    cell = self.cells["Transfer", case, mode]
                    for block, r in zip(samples, calls):
                        cell.append(block[0][0], r[0], r[1], r[5] + r[8])
        assert next(rows, None) is None and len(backends) == 1 and backends <= {"avx2", "avx512"}

    def stress(self, rows, j, host, signatures):
        for step in (0, 1, 5, 2, 4, 3):
            arm = (step + 5 * j) % 6
            tag, case, idx, digest, replay, elapsed, load, exact, faults = next(rows)
            assert (tag, case, idx) == ("case", 22 + arm % 2, arm // 2)
            assert digest == replay and signatures.setdefault(case, [digest, replay]) == [digest, replay]
            condition = CONDITIONS[idx]
            checked = STRESS[case] * 33
            assert exact == [checked] * 3 and faults == [11] * 3 and elapsed > 0
            pin, cpu, wall, bursts, work, active_ns = load
            if idx:
                assert pin == host[4 - idx] and min(work, wall, bursts) > 0 and cpu >= 0 and 5_000_000*bursts <= active_ns <= wall
                assert wall >= elapsed
                self.load[condition, "cpu"] += cpu
                self.load[condition, "wall"] += wall
            else:
                assert load == [0] * 6
            for m in (2, 4, 5):
                self.audits[condition, m].update(valid=4096, rejected=11, bitwise=checked)
            seed = 62001 + 7919 * j + 379 * arm
            for _, block, order in orders(seed, 16, (0, 2, 4, 5)):
                samples = {}
                for mode in order:
                    index, label, outer, calls = next(rows)
                    assert (index, label) == (block, mode) and len(calls) == 64
                    total = 0
                    for i, r in enumerate(calls):
                        t, tail, used, status, receipt, count, span, gap, hits = r
                        assert all(type(x) is int and x >= 0 for x in r)
                        assert t > tail and status == 0 and hits == (64 if mode == 5 else 0)
                        assert gap <= used and (i % 2 or gap == 0)
                        assert count == (checked if mode else 0) and receipt + span <= t + 200
                        if not mode:
                            assert receipt == span == 0
                        total += used
                    assert outer >= total
                    self.cpu[condition, case, mode, j] += total
                    self.outer[condition, case, mode, j] += outer
                    samples[mode] = calls
                for mode in (4, 5):
                    cell = self.cells[condition, case, mode]
                    for a, r in zip(samples[0], samples[mode]):
                        cell.append(a[0], r[0], r[1], r[4] + r[6], block)
        assert next(rows, None) is None

    def read(self, system, j):
        path = ROOT / "study" / f"results-{system}-{j}.zip"
        signatures = {}
        with ZipFile(path) as z:
            extra, soak = f"extra-{j}.jsonl", f"soak-{j}.jsonl"
            assert sorted(z.namelist()) == [extra, "oracle.json", soak]
            assert json.loads(z.read("oracle.json"))["sha256"] == ORACLE
            with z.open(soak) as src:
                rows = map(json.loads, src)
                tag, shard, *host = next(rows)
                mask, core, producer, verifier = host
                assert (tag, shard) == ("host", j)
                assert 0 < core < mask and mask & core == core
                assert producer == mask & -mask and producer & core == producer
                assert verifier == 1 << ((mask ^ core).bit_length() - 1)
                self.stress(rows, j, host, signatures)
            with z.open(extra) as src:
                self.transfer(src, j, host, signatures)
        raw = json.dumps(signatures, sort_keys=True, separators=(",", ":")).encode("ascii")
        assert sha256(raw).hexdigest() == SIGNATURES, (path, signatures)

    @staticmethod
    def context(pairs):
        totals = []
        repeat = []
        assert len(pairs) == 40960
        for off in range(0, len(pairs), 128):
            first, second = pairs[off:off+64], pairs[off+64:off+128]
            totals.extend(tuple(map(sum, zip(*group))) for group in (first, second))
            for (_, x), (_, y) in zip(first, second, strict=True):
                repeat.extend(((x, y), (y, x)))
        measured, baseline = map(sum, zip(*totals))
        return dict(solver_repeat_p95=float(quantile(ordered_ratios(repeat),95)),
                    block_p95=float(quantile(ordered_ratios(totals),95)),
                    pooled_wall_pct=100*(measured-baseline)/baseline,wall_ns=measured,solver_ns=baseline)

    def report(self, panel, tables):
        for condition in ("Transfer", *CONDITIONS):
            stress = condition != "Transfer"
            cases = STRESS if stress else EXTRA
            label = "stress" if stress else "extra_cells"
            for mode in (4, 5):
                keys = dict(panel=panel, mode=NAMES[mode])
                if stress:
                    keys["condition"] = condition
                rows = []
                measured_outer = reference_outer = 0
                for case in cases:
                    data = self.cells[condition, case, mode].score(stress)
                    base = sum(self.cpu[condition, case, 2, j] for j in JOBS)
                    used = sum(self.cpu[condition, case, mode, j] for j in JOBS)
                    assert base > 0 and used > 0
                    if stress:
                        whole = sum(self.outer[condition, case, mode, j] for j in JOBS)
                        ref = sum(self.outer[condition, case, 2, j] for j in JOBS)
                        data["outer_saving"] = 100 * (ref - whole) / ref
                        context = self.context(self.cells[condition,case,mode].ratios)
                        tables['stress_context'].append(dict(**keys,case=case,pair_p95=data['p95'],**context))
                        measured_outer += whole
                        reference_outer += ref
                    rows.append(dict(**keys, case=case, **data, cpu_ns=used, immediate_ns=base,
                                     saving=100 * (base - used) / base))
                tables[label].extend(rows)
                missed = sorted(row["case"] for row in rows if not row["passed"])
                costs = [tuple(sum(self.cpu[condition, c, m, j] for c in cases) for m in (mode, 2))
                         for j in JOBS]
                used, base = map(sum, zip(*costs))
                assert all(b > 0 for _, b in costs)
                summary = dict(**keys, passed=len(cases) - len(missed), miss=" ".join(map(str, missed)),
                               median=max(r["median"] for r in rows), p95=max(r["p95"] for r in rows),
                               cpu_ns=used, immediate_ns=base,
                               saving=100 * (base - used) / base, cpu_pass=int(100 * used <= 78 * base),
                               jobs=sum(100 * t <= 78 * b for t, b in costs))
                if stress:
                    wall = self.load[condition, "wall"]
                    summary["load_pct"] = 100 * self.load[condition, "cpu"] / wall if wall else 0.0
                    summary["outer_saving"] = 100 * (reference_outer - measured_outer) / reference_outer
                tables["stress_panels" if stress else "extra_panels"].append(summary)
            for mode in ((2, 4, 5) if stress else range(2, 8)):
                stats = self.audits[condition, mode]
                assert stats["valid"] == (81920 if stress else 7680)
                tables["extra_audits"].append(dict(panel=panel, condition=condition, mode=NAMES[mode], **stats))


def compare(name, expected):
    keys = [k for k in ("panel", "condition", "case", "mode") if k in expected[0]]

    def key(row):
        return tuple(str(row[k]) for k in keys)

    pending = {key(row): row for row in expected}
    assert len(pending) == len(expected)
    with (ROOT / (name + ".csv")).open(encoding="utf-8", newline="") as stream:
        rows = csv.DictReader(stream)
        assert len(rows.fieldnames) == len(set(rows.fieldnames)) and set(expected[0]) <= set(rows.fieldnames)
        for row in rows:
            index = key(row)
            assert index in pending and None not in row, (name, index)
            for field, value in pending.pop(index).items():
                if type(value) is float:
                    same = isclose(float(row[field]), value, abs_tol=1e-10, rel_tol=0)
                else:
                    same = str(value) == row[field]
                assert same, (name, index, field, row[field], value)
    assert not pending, (name, list(pending))


def main():
    tables = defaultdict(list)
    for system, panel in (("ubuntu-24.04", "Linux"), ("windows-2022", "Windows")):
        study = Study()
        for j in JOBS:
            study.read(system, j)
        study.report(panel, tables)
    assert {k: len(v) for k, v in tables.items()} == dict(
        extra_cells=32, extra_panels=4, stress=24, stress_panels=12, extra_audits=30, stress_context=24)
    for name, rows in tables.items():
        compare(name, rows)
    print("Verified 20 study archives, 122,880 transfer calls, 1,966,080 stress calls and 126 table rows.")


if __name__ == "__main__":
    main()
