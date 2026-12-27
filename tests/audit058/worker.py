"""Exploratory matched repeats from column 21, excluded from qualification.

Each record pairs Pause with Both at one common Wide-derived launch lead,
capped identically, under the same predecessor or small-call position. 'all'
weights every recorded matched call equally (160 per small workload and
24 per larger workload in each job). The summary pools sums over jobs.
Worker effort is the thread counter inside verification, excluding command
receipt and result delivery. Windows uses thread cycles and Linux uses thread
CPU ns. Do not combine absolute counters across OSes. All changes are Pause
minus Both. Time columns are per call. Final time starts at production end.
Worker wait includes instrumented progress checks and time off CPU, overlaps
production, and cannot be added to wall time. Registrations are successful
waiter registrations, not a count of actual sleeps. The jobs_lower columns count jobs
with strictly lower values under Pause. No solver denominator is used here.
"""
from collections import Counter, defaultdict
import csv
from itertools import permutations
import json
from math import prod
from pathlib import Path
from zipfile import ZipFile

if not __debug__:
    raise RuntimeError('Enable assertions')
ROOT = Path(__file__).resolve().parent
ARMS = (4, 5, 6, 7)
SMALL = {0, 1, 8, 22, 23, 24}


def validate(a, values, lead, ready):
    parts = 1 if values <= 32768 else 2 if values <= 65536 else 4
    assert len(a) == 25 and all(type(v) is int and v >= 0 for v in a)
    assert a[0] > a[1] and a[3] == 0 and a[13] == 1
    assert a[4] == 33 * parts and a[7] == 33 * values
    assert a[12] == lead and a[11] == ((lead + 1) * parts if lead else 0)
    assert a[15] == a[17] == a[20] == a[21] == 0 and a[14] <= a[8]
    assert a[10] <= a[5] + 200 and a[5] + a[8] <= a[0] + 200
    if values <= 32768:
        assert a[24] == 0
        assert (1 <= a[18] <= 1025) if ready else a[18] == 0
    else:
        assert a[24] <= 31 * parts and a[19] <= a[18] <= a[19] * a[24]


def load(folder, wave, osname, job):
    groups, schedule = defaultdict(list), defaultdict(list)
    path = folder / f'wave{wave}/results-{osname}-{job}.zip'
    with ZipFile(path) as z, z.open(f'part-{job}.jsonl') as lines:
        for n, line in enumerate(lines):
            r = json.loads(line)
            c, i, block = r[9], r[18], r[21]
            assert len(r) == 22 and (r[0], r[12], i) == (job, wave+6, n % 96)
            assert c == (n // 96 + job + (wave + 6) * 11) % 28
            values = prod(r[1]) * r[2]
            small = values <= 16384
            assert small == (c in SMALL)
            assert (block is not None) == (i % 6 != 5 if small else i % 4 == 0)
            if block is None:
                continue
            order, pre, pairs = block
            assert tuple(sorted(order)) == ARMS and len(pairs) == 4
            assert pre == 8 if small else pre in (0, 2)
            schedule[c].append((pre, order))
            delay = r[7][4][12]
            assert 0 <= delay <= 12 and (not small or delay == 0)
            arms = dict(zip(order, pairs, strict=True))
            for mode, (first, second) in arms.items():
                if small:
                    validate(first, values, 0, False)
                else:
                    assert len(first) == 25 and first[3] == first[12] == 0
                    assert first[7] == (33 * values if pre == 2 else 0)
                cap = 10 if mode >= 5 and 16384 < values <= 32768 else 12
                validate(second, values, min(delay, cap), small and mode >= 6)
            for pos in ((0, 1) if small else (1,)):
                pair = arms[6][pos], arms[7][pos]
                groups[c, 'all'].append(pair)
                groups['all', 'all'].append(pair)
                if small:
                    groups[c, ('first', 'second')[pos]].append(pair)
    assert n + 1 == 2688 and len(groups['all', 'all']) == 1488
    for c in range(28):
        rows = schedule[c]
        assert len(rows) == (80 if c in SMALL else 24)
        for start in range(0, len(rows), 8):
            counts = Counter(pre for pre, _ in rows[start:start+8])
            assert counts == ({8: 8} if c in SMALL else {0: 4, 2: 4})
            for j in (start, start + 4):
                pre, orders = zip(*rows[j:j+4])
                assert len(set(pre)) == 1
                assert all(set(col) == set(ARMS) for col in zip(*orders))
                assert Counter(pair for o in orders for pair in zip(o, o[1:])) == Counter(permutations(ARMS, 2))
    return groups


def totals(rows):
    out = Counter(n=len(rows))
    for name, group in zip(('both', 'pause'), zip(*rows)):
        for label, index in [('effort', 23), ('wall', 0), ('final', 1), ('wait', 14), ('registrations', 24)]:
            out[name + '_' + label] = sum(r[index] for r in group)
        out[name + '_production'] = out[name + '_wall'] - out[name + '_final']
    return out


METRICS = ('effort', 'wall', 'production', 'final', 'wait', 'registrations')


def describe(key, t):
    panel, case, position = key
    result = dict(panel=panel, case=case, position=position, n=t['n'],
                  effort_unit='cycles' if panel.lower().startswith('windows') else 'thread_ns')
    for m in METRICS:
        a, b = t['both_' + m], t['pause_' + m]
        if m == 'effort':
            result.update(both_effort=a, pause_effort=b, effort_delta_pct=100 * (b-a) / a)
        elif m == 'registrations':
            result.update(both_registrations=a/t['n'], pause_registrations=b/t['n'],
                          registrations_delta=(b-a)/t['n'])
        else:
            result[m + '_delta_us'] = (b-a) / (1000 * t['n'])
    return result


def main():
    jobs, panels = [], []
    groups = defaultdict(list)
    for w in range(2):
        for system, label in [('ubuntu-24.04', 'Linux'), ('windows-2022', 'Windows')]:
            panel = label + ' ' + 'AB'[w]
            for j in range(10):
                for (case, pos), rows in load(ROOT, w, system, j).items():
                    key = panel, case, pos
                    t = totals(rows)
                    groups[key].append(t)
                    jobs.append(dict(job=j, **describe(key, t)))
    for key, parts in groups.items():
        assert len(parts) == 10
        row = describe(key, sum(parts, Counter()))
        for m in METRICS:
            row[m + '_jobs_lower'] = sum(t['pause_' + m] < t['both_' + m] for t in parts)
        panels.append(row)
    assert len(panels) == 164 and len(jobs) == 1640
    assert sum(r['n'] for r in panels if r['case'] == 'all') == 59520
    for name, rows in [('worker_jobs', jobs), ('worker', panels)]:
        with (ROOT / (name + '.csv')).open('w', newline='', encoding='utf8') as f:
            writer = csv.DictWriter(f, fieldnames=rows[0])
            writer.writeheader()
            writer.writerows(rows)
    print('Verified 59,520 instrumented Both/Pause call pairs across all 40 jobs.')


if __name__ == '__main__':
    main()
