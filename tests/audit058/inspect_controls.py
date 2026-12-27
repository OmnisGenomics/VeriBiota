"""Independent 058 diagnostic reconstruction. Run after replay.py with Python 3.11+."""
from collections import namedtuple
from hashlib import sha256
from itertools import chain
from math import isclose, prod
from pathlib import Path
from statistics import median
from random import Random
from zipfile import ZipFile
import csv
import json

if not __debug__:
    raise RuntimeError("Enable assertions to check the archived measurements.")

ROOT = Path(__file__).resolve().parent
CASES = [0, 8, 9, 14, 15, 19, 22, 23, 24, 25]
ARMS = ["solver", "publish", "watch", "watch_pause", "both", "pause"]
PAIRS = [(0, 1), (1, 2), (1, 3), (2, 3), (2, 4), (3, 5), (4, 5)]
FROZEN = "a721546f03a2c5117a005141ce79c75d774f817a31d060242849c963b332440c"
Sample = namedtuple("Sample", "total production tail cycles late producer_late worker_late "
                    "handoff_late late_before late_after late_both refs_far pre post receipt replay handoff")


def primary(folder, wave, shard):
    """Recover the frozen Both launch for each primary history exactly once."""
    delays, fingerprints = {}, {}
    with ZipFile(folder / f"results-windows-2022-{shard}.zip") as z:
        for line in z.open(f"part-{shard}.jsonl"):
            r = json.loads(line)
            c, i = r[9], r[18]
            assert (r[0], r[12]) == (shard, wave)
            assert 0 <= c < 28 and 0 <= i < 96 and (c, i) not in delays
            signature = [r[1], r[2], r[4], r[10]]
            assert fingerprints.setdefault(c, signature) == signature
            size = prod(r[1]) * r[2]
            lead = r[7][6][12]
            assert 0 <= lead <= (0 if size <= 16384 else 10 if size <= 32768 else 12)
            delays[c, i] = lead
    assert len(delays) == 2688
    payload = json.dumps([fingerprints[c] for c in range(28)], separators=(",", ":")).encode("ascii")
    assert sha256(payload).hexdigest() == FROZEN
    return delays, fingerprints


def schedule(wave, shard, case, width):
    """Check the exact six-arm permutation for every cycle, round and slot."""
    state = 58001 + wave * 99991 + shard * 101 + case

    def shuffle():
        nonlocal state
        result = list(range(6))
        for i in range(5, 0, -1):
            state = (6364136223846793005 * state + 1) % (1 << 64)
            j = (state >> 32) % (i + 1)
            result[i], result[j] = result[j], result[i]
        return result

    for cycle in range(16 // width):
        labels = shuffle()
        for rnd, shift in enumerate(shuffle()):
            for pos, delta in enumerate((0, 1, 5, 2, 4, 3)):
                yield cycle, rnd, pos, labels[(shift + delta) % 6]


def check(r, arm, size, delay, second):
    """The acknowledgement carries progress units. It never certifies a value."""
    assert len(r) == 25 and all(type(x) is int and x >= 0 for x in r)
    parts = 1 if size <= 32768 else 2 if size <= 65536 else 4
    active = arm >= 2
    watch = arm in (2, 3)
    expected = delay if active else 0
    assert r[0] > r[1] and r[9] <= r[6] and r[10] <= r[0] - r[1]
    assert r[3] == (3 if watch else 0) and r[4] == (33 * parts if arm else 0)
    assert r[7] == (33 * size if arm >= 4 else 0)
    assert r[16] == (33 * parts if watch else 0)
    assert r[11] == ((expected + 1) * parts if expected else 0)
    assert r[12] == expected and r[13] == int(active)
    assert r[14:16] == [0, 0] and r[17] == 0 and r[20:24] == [0, 0, 0, 0]
    assert r[24] <= (31 * parts if active and size > 32768 else 0)
    if active:
        assert r[10] <= r[5] + 200 and r[5] + r[8] <= r[0] + 200
    else:
        assert r[5] == r[8] == r[10] == 0
    assert r[19] <= r[2] and (second or r[19] == 0)
    if active and second:
        assert 1 <= r[18] <= 1025
    else:
        assert r[18] == 0


def observe(a, t, b):
    elapsed, tail = t[:2]
    mid = elapsed - tail
    after = min(tail, max(0, t[5] + t[8] - mid))
    denominator = a[0] + b[0]
    threshold = 11 * denominator
    late = 20 * elapsed >= threshold
    producer = 20 * mid >= threshold
    worker = 20 * mid < threshold <= 20 * (mid + after)
    pre, post = 10 * elapsed >= 11 * a[0], 10 * elapsed >= 11 * b[0]
    assert int(pre and post) <= int(late) <= int(pre or post)
    return Sample(100*(2*elapsed-denominator)/denominator, 200*mid/denominator - 100, 200*tail/denominator,
                  200*t[9]/(a[9]+b[9]) - 100, late, producer, worker, late and not (producer or worker),
                  pre, post, pre and post, 10*max(a[0], b[0]) >= 11*min(a[0], b[0]),
                  100*elapsed/a[0] - 100, 100*elapsed/b[0] - 100,
                  max(0, t[5]-t[10])/1000, after/1000, (tail-after)/1000)


def job(wave, shard):
    folder = ROOT / f"wave{wave - 6}"
    leads, signatures = primary(folder, wave, shard)
    name = f"probe-{wave}-{shard}.jsonl"
    result = {(c, arm): [None] * 96 for c in CASES for arm in range(6)}
    offset = (3 * wave + shard) % len(CASES)
    with ZipFile(folder / f"diagnostic-{shard}.zip") as z:
        assert z.namelist() == [name]
        lines = iter(z.open(name))
        for c in CASES[offset:] + CASES[:offset]:
            shape, f, digest, replay = signatures[c]
            size = prod(shape) * f
            width = 1 + int(size <= 16384)
            for cycle, rnd, pos, arm in schedule(wave, shard, c, width):
                r = json.loads(next(lines))
                assert len(r) == 18 and r[:5] == [wave, shard, c, shape, f]
                assert r[6:8] == [digest, replay] and r[12:16] == [cycle, rnd, pos, arm]
                costs, legs = r[16:]
                assert len(costs) == len(legs) == 3
                for leg, cost in zip(legs, costs, strict=True):
                    assert len(leg) == width and sum(row[2] for row in leg) == cost
                for phase, triple in enumerate(zip(*legs, strict=True)):
                    i = width * (6*cycle + rnd) + phase
                    for mode, row in zip((0, arm, 0), triple, strict=True):
                        check(row, mode, size, leads[c, i], phase == 1)
                    assert result[c, arm][i] is None
                    result[c, arm][i] = observe(*triple)
        assert next(lines, None) is None
    assert all(None not in g for g in result.values())
    return result


def p95(values):
    a = sorted(values)
    i, rem = divmod(19 * (len(a) - 1), 20)
    return a[i] + rem * (a[i+1] - a[i]) / 20


def summary(rows):
    vals = Sample(*zip(*rows))
    out = dict(n=len(rows), median=median(vals.total), p95=p95(vals.total),
               producer_median=median(vals.production), tail_median=median(vals.tail),
               cycles_median=median(vals.cycles), before_p95=p95(vals.pre), after_p95=p95(vals.post),
               receipt_delay_us=median(vals.receipt), replay_after_us=median(vals.replay),
               handoff_us=median(vals.handoff))
    for field in Sample._fields[4:12]:
        out[field] = sum(getattr(vals, field))
    return out


def draws_for(panel, size):
    rng = Random(58100 + panel)
    return [tuple(10 * (slot // 10) + rng.randrange(10) for slot in range(size))
            for _ in range(4000)]


def contrast(left, right, draws):
    groups = [list(zip(x, y, strict=True)) for x, y in zip(left, right, strict=True)]
    pairs = list(chain.from_iterable(groups))
    rates = [sum(y.late - x.late for x, y in g) for g in groups]
    simulated = sorted(sum(rates[j] for j in draw) for draw in draws)
    out = dict(n=len(pairs), rate_delta=100 * sum(rates) / len(pairs),
               low=100 * simulated[99] / len(pairs), high=100 * simulated[-101] / len(pairs),
               jobs_positive=sum(median(y.total-x.total for x, y in g) > 0 for g in groups),
               late_jobs_positive=sum(n > 0 for n in rates))
    for col, field in enumerate(Sample._fields[:4]):
        out[field + "_delta"] = median(y[col] - x[col] for x, y in pairs)
    return out


def read(name, fields):
    with (ROOT / name).open(newline="", encoding="utf8") as f:
        rows = list(csv.DictReader(f))
    index = {tuple(r[k] for k in fields): r for r in rows}
    assert len(index) == len(rows)
    return index


def verify(table, key, expected):
    actual = table.pop(key)
    for field, x in expected.items():
        if isinstance(x, int):
            assert int(actual[field]) == x, (key, field, actual[field], x)
        else:
            assert isclose(float(actual[field]), x, rel_tol=0, abs_tol=1e-6), (key, field, actual[field], x)


def main():
    results = [job(w, j) for w in (6, 7) for j in range(10)]
    summary_rows = read("diagnostic.csv", ("panel", "case", "mode"))
    paired_rows = read("paired.csv", ("panel", "case", "left", "right"))
    panels = (("Hosted A", results[:10]), ("Hosted B", results[10:]), ("Hosted", results))
    for number, (label, jobs) in enumerate(panels):
        draws = draws_for(number, len(jobs))
        for case in ["all", *CASES]:
            subset = CASES if case == "all" else [case]
            groups = [[[r for c in subset for r in j[c, arm]] for j in jobs] for arm in range(6)]
            for name, group in zip(ARMS, groups, strict=True):
                verify(summary_rows, (label, str(case), name), summary(list(chain.from_iterable(group))))
            for a, b in PAIRS:
                verify(paired_rows, (label, str(case), ARMS[a], ARMS[b]), contrast(groups[a], groups[b], draws))
    assert not summary_rows and not paired_rows
    print("Checked 115,200 targets, 230,400 references, 198 summaries and 231 paired contrasts.")


if __name__ == "__main__":
    main()
