"""Reconstruct the 060 diagnostics directly from all 20 raw archives.

Run after blocks.csv and focus.csv are available. Python 3.11+ with assertions.
No other scoring modules, intermediate tables or primary measurements are used.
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
    raise RuntimeError("Enable assertions")

ROOT = Path(__file__).resolve().parent
SYSTEMS = {"ubuntu-24.04": "Linux", "windows-2022": "Windows"}
WAVES = {10: "A", 11: "B"}
CPUS = {2: "Immediate", 4: "Wide"}
ARMS = ("Wide", "Fused", "Delay", "Combined")
# SHA-256 of the frozen 055 fixture signatures and exact-oracle test vectors.
FROZEN = "a721546f03a2c5117a005141ce79c75d774f817a31d060242849c963b332440c"
ORACLE = "eab314663c5773a6a80824546b9c954be3496b1bfb7554ca0fa12ecd823f0dd6"


def schedule(wave, shard, sites):
    """Decode the exact seed and Williams design for all 2,048 targets."""
    state = 60001 + 99991 * wave + 101 * shard + sites

    def permute():
        nonlocal state
        a = list(range(4))
        for i in (3, 2, 1):
            state = (state * 6364136223846793005 + 1) % (2**64)
            j = (state >> 32) % (i + 1)
            a[i], a[j] = a[j], a[i]
        return a

    for cycle in range(128):
        labels = permute()
        for start in permute():
            for displacement in (0, 1, -1, 2):
                yield cycle, labels[(start + displacement) % 4]


def check_row(r, values, active=True):
    assert len(r) == 25 and all(type(x) is int and 0 <= x < 2**64 for x in r)
    assert r[0] > r[1] and r[3] == 0 and r[6] >= r[9]
    if not active:
        assert not any(r[3:6] + r[7:9] + r[10:])
        return
    parts = 1 if values <= 32768 else 2 if values <= 65536 else 4
    assert (r[4], r[7], r[13]) == (33 * parts, 33 * values, 1)
    assert r[11] == ((r[12] + 1) * parts if r[12] else 0)
    assert r[10] <= r[0] - r[1] and r[10] <= r[5] + 200
    assert r[5] + r[8] <= r[0] + 200
    assert r[18:20] == r[22:24] == [0, 0]
    assert r[24] <= (31 * parts if values > 32768 else 0)


def check_block_calls(rows, values, mode):
    """Replay the Wide learner continuously across both blocks of 48 calls."""
    assert len(rows) == 96
    history = []
    lead = guard = strikes = 0
    for i, r in enumerate(rows):
        check_row(r, values)
        assert r[12] == max(0, lead - int(guard > 0))
        if mode == 2 or values <= 16384:
            assert not any(r[14:])
            continue
        production = r[0] - r[1]
        wait, probe, end, following = r[14:18]
        assert production <= end <= r[0] and wait <= r[8]
        assert probe == int(i < 3 or i % 8 == 0)
        if probe:
            busy = max(0, end - r[10] - wait)
            history.append(32 * max(0, production - busy) // production)
            lead = min(12, median_low(history[-3:]))
        else:
            assert wait == 0
        overhang = end - production
        strikes = strikes + 1 if 40 * overhang > production else 0
        if strikes >= 2:
            lead = max(0, lead - 1)
            strikes = 0
        guard = 4 if 80 * overhang > production else max(0, guard - 1)
        assert r[20:22] == [lead, guard] and following == max(0, lead - int(guard > 0))


def check_target(row, arm, sites):
    check_row(row, sites)
    assert row[12] == (2 if arm >= 2 else 0)
    assert not any(row[14:21] + row[22:])
    assert row[21] == (64 if arm % 2 else 0)


def decode(path, wave, shard, signatures, cpu, targets):
    with ZipFile(path) as archive:
        leaf = f"study-{shard}.jsonl"
        assert sorted(archive.namelist()) == ["oracle.json", leaf]
        assert json.loads(archive.read("oracle.json"))["sha256"] == ORACLE
        rows = map(json.loads, archive.read(leaf).splitlines())

    host, w, j, isa, mask, own, producer, worker = next(rows)
    assert (host, w, j) == ("host", wave, shard) and isa in ("avx2", "avx512")
    assert producer == (mask & -mask) and own & producer and own & mask == own
    assert mask & ~own and worker == 1 << ((mask & ~own).bit_length() - 1)
    for slot in range(30):
        tag, pos, case, shape, fields, digest, replay = next(rows)
        assert (tag, pos) == ("case", slot)
        assert case == ((slot + shard + 11 * wave) % 28 if slot < 28 else 23)
        transfer = slot >= 28 and (slot + shard + wave) % 2 == 1
        key = 28 if transfer else case
        sig = [shape, fields, digest, replay]
        assert signatures.setdefault(key, sig) == sig
        n = prod(shape) * fields
        if slot < 28:
            outer_mode = 2 if (wave + shard + case) % 2 == 0 else 4
            calls = defaultdict(list)
            for b in range(4):
                label, idx, block, mode, outer, samples = next(rows)
                expected = outer_mode if b in (0, 3) else 6 - outer_mode
                assert (label, idx, block, mode) == ("block", case, b, expected)
                assert type(outer) is int and len(samples) == 48
                calls[mode].extend(samples)
                inner = [s[2] for s in samples]
                assert outer >= sum(inner)
                cpu[mode].update(outer_ns=outer, inner_ns=sum(inner), outer_zero=int(outer == 0),
                                 inner_zero=inner.count(0), blocks=1, calls=len(inner))
            for mode in CPUS:
                check_block_calls(calls[mode], n, mode)
            continue

        assert shape == ([14, 13, 17] if transfer else [13, 12, 15])
        assert fields == 1 and digest == replay and len(bytes.fromhex(digest)) == 32
        for arm in range(4):
            label, index, exact, faults = next(rows)
            assert (label, index, faults) == ("audit", arm, 99)
            check_target(exact, arm, n)
        for cycle, arm in schedule(wave, shard, n):
            label, rep, index, a, r, b = next(rows)
            assert (label, rep, index) == ("target", cycle, arm)
            check_row(a, n, False)
            check_row(b, n, False)
            check_target(r, arm, n)
            targets["Transfer" if transfer else "23", arm].append(
                (a[0], b[0], r[0], r[0] - r[1], r[5] + r[8], r[8]))
    assert next(rows, None) is None


def summarize(panel, scenario, arm, events):
    assert len(events) == 2560
    overhead, span = [], []
    phases = Counter()
    for a, b, total, production, worker, duration in events:
        overhead.append(Fraction(200 * total, a + b) - 100)
        span.append(duration)
        threshold = 11 * (a + b)
        if 20 * total >= threshold:
            if 20 * production >= threshold:
                phases["production"] += 1
            elif 20 * worker >= threshold:
                phases["worker"] += 1
            else:
                phases["handoff"] += 1
    late = sum(x >= 10 for x in overhead)
    assert late == sum(phases.values())
    both = sum(10 * t >= 11 * max(a, b) for a, b, t, *_ in events)
    assert both <= late
    return dict(panel=panel, scenario=scenario, arm=ARMS[arm], n=len(events),
                median=float(median(overhead)),
                p95=float(quantiles(overhead, n=100, method="inclusive")[94]),
                late=late, production=phases["production"], worker=phases["worker"],
                handoff=phases["handoff"], worker_us=median(span) / 1000, late_both=both)


def compare(filename, rows, keys):
    def identity(r):
        return tuple(r[k] for k in keys)
    with (ROOT / filename).open(newline="", encoding="utf-8") as f:
        reader = csv.DictReader(f)
        assert sorted(reader.fieldnames) == sorted(rows[0])
        source = list(reader)
    pending = {identity(r): r for r in source}
    assert len(pending) == len(source) == len(rows)
    for row in rows:
        key = identity(row)
        found = pending.pop(key)
        for name, value in row.items():
            if isinstance(value, float):
                same = isclose(value, float(found[name]), rel_tol=1e-12, abs_tol=1e-11)
            else:
                same = str(value) == found[name]
            assert same, (filename, key, name, value, found[name])
    assert not pending


def main():
    files = set()
    signatures = {}
    blocks, focus = [], []
    for system, wave in product(SYSTEMS, WAVES):
        panel = f"{SYSTEMS[system]} {WAVES[wave]}"
        cpu, targets = defaultdict(Counter), defaultdict(list)
        for shard in range(5):
            path = ROOT / "diag" / f"study-{system}-{wave}-{shard}.zip"
            files.add(path)
            decode(path, wave, shard, signatures, cpu, targets)
        for mode in CPUS:
            totals = cpu[mode]
            assert totals["blocks"] == 280 and totals["calls"] == 13440
            stats = dict(panel=panel, mode=CPUS[mode], **totals)
            for window in ("outer", "inner"):
                ref = cpu[2][window + "_ns"]
                stats[window + "_save"] = 100 * (ref - totals[window + "_ns"]) / ref
            blocks.append(stats)
        for scenario, arm in product(("23", "Transfer"), range(4)):
            focus.append(summarize(panel, scenario, arm, targets[scenario, arm]))
    assert files == set((ROOT / "diag").glob("study-*.zip")) and len(files) == 20
    payload = json.dumps([signatures[c] for c in range(28)], separators=(",", ":")).encode("ascii")
    assert sha256(payload).hexdigest() == FROZEN and signatures[28][2] != signatures[23][2]
    assert len(blocks) == 8 and len(focus) == 32
    compare("blocks.csv", blocks, ("panel", "mode"))
    compare("focus.csv", focus, ("panel", "scenario", "arm"))
    print("Independent diagnostics matched 2,240 CPU blocks, 107,520 calls and 81,920 bracketed targets.")


if __name__ == "__main__":
    main()
