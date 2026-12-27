"""Verify and summarize VERIBIOTA-059 Windows diagnostics, outside qualification.

Targets use the mean of two bracketing solver times at the same position.
Each contrast pairs the same schedule, workload, round and pair position.
Differences are right minus left (sibling minus split for placement). Each
time or cycle delta is a median of paired percentage-point changes. The
late-rate range uses 4,000 whole-job draws within suites. A single fixed
VM has no between-host range. Its schedule counts are descriptive.
"""
from collections import namedtuple
import csv
from hashlib import sha256
from itertools import chain
import json
from math import prod
from pathlib import Path
from random import Random
from statistics import median
from zipfile import ZipFile

if not __debug__:
    raise RuntimeError("Enable assertions for archived measurement checks.")
ROOT = Path(__file__).resolve().parent
CASES = (8, 23, 24, 27)
PLACES = ("split", "sibling")
ARMS = ("solver", "publish", "final", "periodic", "spin", "private", "live", "both")
PAIRS = ((0, 1), (1, 2), (2, 3), (3, 4), (1, 4), (4, 5), (5, 6), (6, 7), (1, 7))
WAVES = (8, 9)
KEYS = tuple((w, j) for w in WAVES for j in range(10))
FROZEN = "a721546f03a2c5117a005141ce79c75d774f817a31d060242849c963b332440c"
LEADS = "5f5d61f0f082a8c6734dbda1f8019d9b740655059b99023c1c99eb690d40603c"
Sample = namedtuple("Sample", "total production tail cycles late producer_late worker_late "
                    "handoff_late late_before late_after late_both refs_far pre post receipt "
                    "replay handoff worker_cycles")


def primary(wave, shard):
    """Confirm frozen workload identities and recover the hosted runner topology."""
    signatures, topology = {}, set()
    path = ROOT / f"wave{wave-8}/results-windows-2022-{shard}.zip"
    with ZipFile(path) as z:
        for line in z.open(f"part-{shard}.jsonl"):
            r = json.loads(line)
            assert (r[0], r[12]) == (shard, wave)
            sig = [r[1], r[2], r[4], r[10]]
            assert signatures.setdefault(r[9], sig) == sig
            topology.add((r[3], r[8], r[13], r[14]))
    payload = json.dumps([signatures[c] for c in range(28)], separators=(",", ":")).encode()
    assert sha256(payload).hexdigest() == FROZEN and len(topology) == 1
    return signatures, topology.pop()


def schedule(wave, shard, c, width):
    state = 59001 + wave*99991 + shard*101 + c

    def shuffle():
        nonlocal state
        result = list(range(8))
        for i in range(7, 0, -1):
            state = (6364136223846793005 * state + 1) % (1 << 64)
            j = (state >> 32) % (i + 1)
            result[i], result[j] = result[j], result[i]
        return result

    for cycle in range(4 // width):
        labels = shuffle()
        for rnd, offset in enumerate(shuffle()):
            for position, delta in enumerate((0, 1, 7, 2, 6, 3, 5, 4)):
                yield cycle, rnd, position, labels[(offset + delta) % 8]


def check(r, arm, size, delay, second):
    """Separate acknowledgements, private replay and live verification."""
    assert len(r) == 25 and all(type(x) is int and x >= 0 for x in r)
    parts = 1 if size <= 32768 else 2 if size <= 65536 else 4
    active = arm >= 2
    expected = delay if active else 0
    assert r[0] > r[1] and 0 < r[9] <= r[6] and r[10] <= r[0] - r[1]
    assert r[3] == (3 if 2 <= arm <= 4 else 4 if arm == 5 else 0)
    assert r[4] == (33 * parts if arm else 0)
    assert r[7] == (33 * size if arm >= 5 else 0)
    assert r[16] == {2: 1, 3: 4, 4: 33*parts}.get(arm, 0)
    assert r[11] == ((expected + 1) * parts if expected else 0)
    assert r[12] == expected and r[13] == int(active)
    assert r[14:16] == [0, 0] and r[17] == 0 and r[20:23] == [0, 0, 0]
    if arm == 7 and size > 32768:
        assert r[24] <= 31 * parts
    else:
        assert r[24] == {2: 1, 3: 4}.get(arm, 0)
    if active:
        assert r[10] <= r[5] + 200 and r[5] + r[8] <= r[0] + 200
    else:
        assert r[5] == r[8] == r[10] == r[23] == 0
    assert r[19] <= r[2] and (second or r[19] == 0)
    if active and second:
        assert 1 <= r[18] <= 1025
    else:
        assert r[18] == 0


def observe(a, t, b):
    elapsed, tail = t[:2]
    mid = elapsed - tail
    after = min(tail, max(0, t[5] + t[8] - mid))
    scale = a[0] + b[0]
    threshold = 11 * scale
    late = 20*elapsed >= threshold
    producer = 20*mid >= threshold
    worker = 20*mid < threshold <= 20*(mid+after)
    pre, post = 10*elapsed >= 11*a[0], 10*elapsed >= 11*b[0]
    assert (pre and post) <= late <= (pre or post)
    cycles = a[9] + b[9]
    return Sample(100*(2*elapsed-scale)/scale, 100*(2*mid-scale)/scale, 200*tail/scale,
                  100*(2*t[9]-cycles)/cycles, late, producer, worker, late and not (producer or worker),
                  pre, post, pre and post, 10*max(a[0], b[0]) >= 11*min(a[0], b[0]),
                  100*(elapsed-a[0])/a[0], 100*(elapsed-b[0])/b[0],
                  max(0, t[5]-t[10])/1000, after/1000, (tail-after)/1000, t[23])


def decode(lines, wave, shard, signatures, leads):
    groups = {(p, c, arm): [None]*32 for p in PLACES for c in CASES for arm in ARMS}
    lanes = set()
    for slot in range(len(CASES)):
        c = CASES[(slot + shard + 3*wave) % len(CASES)]
        shape, fields, digest, replay = signatures[c]
        size = prod(shape) * fields
        width = 1 + int(size <= 16384)
        delays = leads[str(wave)][str(shard)][str(c)]
        assert len(delays) == 32
        for k in range(2):
            place = (k + shard + wave + slot) % 2
            for cy, rnd, pos, arm in schedule(wave, shard, c, width):
                r = json.loads(next(lines))
                assert len(r) == 19 and r[:5] == [wave, shard, c, shape, fields]
                assert r[6:8] == [digest, replay] and r[12:16] == [cy, rnd, pos, arm] and r[18] == place
                mask, core, pin, other = r[8:12]
                assert r[5] in ("avx2", "avx512") and pin == mask & -mask and (mask & core) == core
                sibling, split = core & ~pin, mask & ~core
                assert pin & core and sibling and split
                assert other == (sibling & -sibling if place else 1 << (split.bit_length()-1))
                lanes.add((r[5], mask, core, pin))
                costs, legs = r[16:18]
                assert len(costs) == len(legs) == 3
                for leg, cost in zip(legs, costs, strict=True):
                    assert len(leg) == width and sum(row[2] for row in leg) == cost
                for phase, triple in enumerate(zip(*legs, strict=True)):
                    i = width * (8*cy + rnd) + phase
                    delay = delays[i]
                    assert type(delay) is int and 0 <= delay <= (0 if width == 2 else 12)
                    for m, row in zip((0, arm, 0), triple, strict=True):
                        check(row, m, size, delay, phase == 1)
                    dest = groups[PLACES[place], c, ARMS[arm]]
                    assert dest[i] is None
                    dest[i] = observe(*triple)
    assert next(lines, None) is None and len(lanes) == 1
    assert all(None not in g for g in groups.values())
    return lanes.pop(), groups


def read_all():
    leads = json.loads((ROOT / "leads.json").read_bytes())
    canonical = json.dumps(leads, sort_keys=True, separators=(",", ":")).encode("ascii")
    assert sha256(canonical).hexdigest() == LEADS
    shapes = {key: primary(*key) for key in KEYS}
    fixed_lanes = set()
    data = {}
    with ZipFile(ROOT / "fixed.zip") as fixed:
        assert sorted(fixed.namelist()) == sorted(f"probe-{w}-{j}.jsonl" for w, j in KEYS)
        for key, (signatures, host) in shapes.items():
            w, j = key
            name = f"probe-{w}-{j}.jsonl"
            with ZipFile(ROOT / f"wave{w-8}/diagnostic-{j}.zip") as archive:
                assert archive.namelist() == [name]
                with archive.open(name) as lines:
                    lanes, rows = decode(iter(lines), w, j, signatures, leads)
                assert lanes == host
                data["Hosted", key] = lanes, rows
            with fixed.open(name) as lines:
                lanes, rows = decode(iter(lines), w, j, signatures, leads)
            fixed_lanes.add(lanes)
            data["Fixed", key] = lanes, rows
    assert len(fixed_lanes) == 1
    return data


def p95(values):
    a = sorted(values)
    i, rem = divmod(19 * (len(a)-1), 20)
    return ((20-rem)*a[i] + rem*a[i+1])/20


def summary(rows):
    vals = Sample(*zip(*rows))
    out = dict(n=len(rows), median=median(vals.total), p95=p95(vals.total),
               producer_median=median(vals.production), tail_median=median(vals.tail),
               cycles_median=median(vals.cycles), before_p95=p95(vals.pre), after_p95=p95(vals.post),
               receipt_delay_us=median(vals.receipt), replay_after_us=median(vals.replay),
               handoff_us=median(vals.handoff), worker_cycles_median=median(vals.worker_cycles))
    for field in Sample._fields[4:12]:
        out[field] = sum(getattr(vals, field))
    assert out["late"] == out["producer_late"] + out["worker_late"] + out["handoff_late"]
    return out


def draws_for(panel, size):
    rng = Random(59100 + panel)
    return [tuple(10*(slot//10) + rng.randrange(10) for slot in range(size)) for _ in range(4000)]


def contrast(left, right, draws):
    groups = [list(zip(x, y, strict=True)) for x, y in zip(left, right, strict=True)]
    pairs = list(chain.from_iterable(groups))
    rates = [sum(y.late - x.late for x, y in g) for g in groups]
    simulated = sorted(sum(rates[j] for j in draw) for draw in draws)
    out = dict(n=len(pairs), rate_delta=100*sum(rates)/len(pairs),
               low=100*simulated[99]/len(pairs) if draws else None,
               high=100*simulated[3899]/len(pairs) if draws else None,
               jobs_positive=sum(median(y.total - x.total for x, y in g) > 0 for g in groups),
               late_jobs_positive=sum(n > 0 for n in rates))
    out["worker_cycles_delta"] = median(y.worker_cycles - x.worker_cycles for x, y in pairs)
    for col, field in enumerate(Sample._fields[:4]):
        out[field + "_delta"] = median(y[col] - x[col] for x, y in pairs)
    return out


def tables(data):
    diag, paired, placement, jobs = [], [], [], []
    for host in ("Hosted", "Fixed"):
        for panel, (suffix, keys) in enumerate(((" A", KEYS[:10]), (" B", KEYS[10:]), ("", KEYS))):
            tag = host + suffix
            draws = draws_for(panel, len(keys)) if host == "Hosted" else ()
            for case in ("all", *CASES):
                cases = CASES if case == "all" else (case,)
                groups = {}
                for place in PLACES:
                    for mode in ARMS:
                        samples = [[x for c in cases for x in data[host, key][1][place, c, mode]]
                                   for key in keys]
                        groups[place, mode] = samples
                        diag.append(dict(panel=tag, case=case, place=place, mode=mode,
                                         **summary(list(chain.from_iterable(samples)))))
                        if not suffix:
                            for key, group in zip(keys, samples, strict=True):
                                w, j = key
                                isa, mask, core, pin = data[host, key][0]
                                jobs.append(dict(panel=tag, suite="AB"[w-8], shard=j, case=case,
                                                 place=place, mode=mode, isa=isa, mask=mask,
                                                 core=core, pin=pin, **summary(group)))
                    for x, y in PAIRS:
                        a, b = ARMS[x], ARMS[y]
                        paired.append(dict(panel=tag, case=case, place=place, left=a, right=b,
                                           **contrast(groups[place, a], groups[place, b], draws)))
                for mode in ARMS:
                    placement.append(dict(panel=tag, case=case, mode=mode,
                                          **contrast(groups["split", mode], groups["sibling", mode], draws)))
    assert (len(diag), len(paired), len(placement), len(jobs)) == (480, 540, 240, 3200)
    assert sum(r["n"] for r in jobs if r["case"] == "all") == 81920
    return dict(diagnostic=diag, paired=paired, placement=placement, jobs=jobs)


def main():
    result = tables(read_all())
    for key, rows in result.items():
        file = "schedules" if key == "jobs" else key
        with (ROOT / (file + ".csv")).open("w", newline="", encoding="utf8") as f:
            writer = csv.DictWriter(f, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    del result["jobs"]
    (ROOT / "diagnostics.json").write_text(json.dumps(result, separators=(",", ":"), allow_nan=False),
                                           encoding="utf8")
    print("Checked 81,920 Windows targets, 163,840 references, 480 summaries and 780 contrasts.")


if __name__ == "__main__":
    main()
