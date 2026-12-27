"""Independently validate the VERIBIOTA-061 Windows probes and both diagnostic tables.

Run python crosscheck.py beside wave0, wave1, cross.csv and targets.csv.
Uses only the standard library. All bracketed times and thresholds are in ns.
"""
from collections import Counter, defaultdict
import csv
from fractions import Fraction
from hashlib import sha256
from itertools import product
import json
from math import isclose, prod
from pathlib import Path
from statistics import median, median_low, quantiles
from zipfile import ZipFile

if not __debug__:
    raise RuntimeError("Enable Python assertions for verification")

ROOT = Path(__file__).resolve().parent
ORACLE = "eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6"
FIXTURES = "a721546f03a2c5117a005141ce79c75d774f817a31d060242849c963b332440c"
CROSS = (0, 8)
PAIRS = (1, 2, 18, 23, 26)
MODES = {4: "Wide", 5: "Fused"}


def schedule(wave, shard):
    """Reconstruct every case header and (cycle, producer, verifier, mode)."""
    seed = 61001 + 99991 * wave + 101 * shard

    def shuffle(items):
        nonlocal seed
        items = list(items)
        for right in reversed(range(1, len(items))):
            seed = (6364136223846793005 * seed + 1) & ((1 << 64) - 1)
            left = (seed >> 32) % (right + 1)
            items[left], items[right] = items[right], items[left]
        return items

    arms = list(product(CROSS, CROSS, (4, 5)))
    for case in shuffle((0,) + PAIRS):
        yield case
        if case == 0:
            for cycle in range(32):
                ordered = shuffle(arms)
                for shift in shuffle(range(8)):
                    for step in (0, 1, -1, 2, -2, 3, -3, 4):
                        yield cycle, *ordered[(shift + step) % 8]
        else:
            for cycle in range(48):
                a, b = shuffle((4, 5))
                for mode in (a, b, b, a):
                    yield cycle, case, case, mode


def primary_signatures(lines, wave, shard, host):
    assert len(lines) == 96 * 28
    signatures = [None] * 28
    for index, raw in enumerate(lines):
        slot, block = divmod(index, 96)
        case = (slot + shard + 11 * wave) % 28
        r = json.loads(raw)
        assert len(r) == 22 and [r[8], *r[13:16]] == host
        assert (r[0], r[9], r[11], r[12], r[18], r[19]) == (shard, case, 0, wave, block, [0, 0])
        signature = [r[1], r[2], r[4], r[10]]
        if not block:
            signatures[case] = signature
        assert signatures[case] == signature
    payload = json.dumps(signatures, separators=(",", ":")).encode("ascii")
    assert sha256(payload).hexdigest() == FIXTURES and signatures[0] == signatures[8]
    return signatures


def check_base(row):
    assert len(row) == 25 and all(type(n) is int and 0 <= n < 2**64 for n in row)
    assert row[0] > row[1] and row[3] == 0 and row[6] >= row[9]


def check_history(history, mode, signature):
    shape, fields, *_ = signature
    size = prod(shape) * fields
    parts = 1 if size <= 32768 else 2 if size <= 65536 else 4
    # All seven diagnostic expressions have exactly one rate per stage.
    hits = 64 * (1 if size <= 4096 else shape[0]) if mode == 5 else 0
    lead = strikes = guard = 0
    slack = []
    for i, r in enumerate(history):
        check_base(r)
        production = r[0] - r[1]
        launch, ready, actual, sent, wait, probe, end, following = r[10:18]
        assert r[4] == 33 * parts and r[7] == 33 * size and sent == 1
        assert launch <= production and launch <= r[5] + 200 and r[5] + r[8] <= r[0] + 200
        assert actual == max(0, lead - int(guard > 0))
        assert ready == ((actual + 1) * parts if actual else 0)
        assert r[18:20] == [0, 0] and r[22:24] == [0, hits]
        assert r[24] <= (31 * parts if size > 32768 else 0)
        if size <= 16384:
            assert wait == probe == end == following == r[20] == r[21] == 0
            continue
        assert production <= end <= r[0] and wait <= r[8]
        assert probe == int(i < 3 or i % 8 == 0)
        if probe:
            busy = max(0, end - launch - wait)
            slack.append(32 * max(0, production - busy) // production)
            lead = min(12, median_low(slack[-3:]))
        else:
            assert wait == 0
        tail = end - production
        strikes = strikes + 1 if tail * 40 > production else 0
        if strikes == 2:
            strikes = 0
            lead = max(0, lead - 1)
        guard = 4 if tail * 80 > production else max(0, guard - 1)
        assert r[20:22] == [lead, guard] and following == max(0, lead - int(guard > 0))


def load(path, wave, shard, groups):
    with ZipFile(path) as archive:
        part, probe = f"part-{shard}.jsonl", f"probe-{shard}.jsonl"
        assert sorted(archive.namelist()) == ["oracle.json", part, probe]
        assert json.loads(archive.read("oracle.json"))["sha256"] == ORACLE
        lines = archive.read(probe).splitlines()
        assert len(lines) == 3015
        rows = map(json.loads, lines)
        tag, w, j, *host = next(rows)
        assert (tag, w, j) == ("host", wave, shard)
        mask, core, pin, other = host
        assert 0 < core < mask < 2**64 and core & mask == core
        assert pin == mask & -mask and pin & core == pin
        assert other == 1 << ((mask ^ core).bit_length() - 1)
        signatures = primary_signatures(archive.read(part).splitlines(), wave, shard, host)

    histories = defaultdict(list)
    for expected in schedule(wave, shard):
        raw = next(rows)
        if type(expected) is int:
            assert raw == ["case", expected, *signatures[expected][2:]]
            continue
        cycle, producer, verifier, mode, triplet = raw
        assert tuple(raw[:4]) == expected, (path, expected, raw[:4])
        a, r, b = triplet
        for ref in (a, b):
            check_base(ref)
            assert not any(ref[3:6] + ref[7:9] + ref[10:])
        key = producer, verifier, mode
        histories[key].append(r)
        groups[key].append((a[0], b[0], r[0], r[0] - r[1], r[5] + r[8], r[8]))
    assert next(rows, None) is None
    expected_counts = dict.fromkeys(product(CROSS, CROSS, MODES), 256)
    expected_counts.update({(k, k, m): 96 for k, m in product(PAIRS, MODES)})
    assert {key: len(v) for key, v in histories.items()} == expected_counts
    for (p, v, m), history in histories.items():
        assert signatures[p] == signatures[v]
        check_history(history, m, signatures[v])


def summarize(panel, key, events):
    producer, verifier, mode = key
    assert len(events) == (2560 if producer in CROSS else 960)
    costs = [Fraction(200 * total, a + b) - 100 for a, b, total, *_ in events]
    late = sum(cost >= 10 for cost in costs)
    both = sum(10 * total >= 11 * max(a, b) for a, b, total, *_ in events)
    phases = Counter()
    for a, b, total, production, worker, _ in events:
        target = 11 * (a + b)
        if 20 * total >= target:
            if 20 * production >= target:
                phases["production"] += 1
            elif 20 * worker >= target:
                phases["worker"] += 1
            else:
                phases["handoff"] += 1
    assert both <= late == sum(phases.values())
    return dict(panel=panel, producer=producer, verifier=verifier, mode=MODES[mode],
                n=len(costs), median=float(median(costs)),
                p95=float(quantiles(costs, n=100, method="inclusive")[94]),
                late=late, production=phases["production"], worker=phases["worker"],
                handoff=phases["handoff"], late_both=both,
                solver_us=median(a + b for a, b, *_ in events) / 2000,
                worker_us=median(e[-1] for e in events) / 1000)


def compare(name, results):
    def key(row):
        return tuple(str(row[k]) for k in ("panel", "producer", "verifier", "mode"))

    expected = {key(row): row for row in results}
    assert len(expected) == len(results)
    with (ROOT / name).open(newline="", encoding="utf-8") as stream:
        rows = csv.DictReader(stream)
        assert sorted(rows.fieldnames) == sorted(results[0])
        for actual in rows:
            k = key(actual)
            assert k in expected and None not in actual, (name, k)
            for field, value in expected.pop(k).items():
                if isinstance(value, float):
                    same = isclose(value, float(actual[field]), rel_tol=1e-12, abs_tol=1e-11)
                else:
                    same = str(value) == actual[field]
                assert same, (name, k, field, value, actual[field])
    assert not expected, (name, list(expected))


def main():
    cross, targets = [], []
    for wave, panel in enumerate(("Windows A", "Windows B"), start=12):
        folder = ROOT / f"wave{wave - 12}"
        groups = defaultdict(list)
        for shard in range(10):
            load(folder / f"results-windows-2022-{shard}.zip", wave, shard, groups)
        for key, events in groups.items():
            row = summarize(panel, key, events)
            if key[0] in CROSS:
                cross.append(row)
            if key[0] == key[1]:
                targets.append(dict(case=key[0], **row))
    assert len(cross) == 16 and len(targets) == 28
    compare("cross.csv", cross)
    compare("targets.csv", targets)
    print("Windows diagnostics matched 60,160 targets, 120,320 solver calls and 44 table rows.")


if __name__ == "__main__":
    main()
