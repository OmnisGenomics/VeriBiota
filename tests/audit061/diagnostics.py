"""Score the Windows crossover and separate single-call experiment."""
from collections import Counter, defaultdict
from fractions import Fraction
import json
from math import prod
from random import Random
from statistics import median
from zipfile import ZipFile

from independent import Policy
from replay import ROOT, RUNS, PIN, MODES, JOBS, out, q, topology

PAIRS = [1, 2, 18, 23, 26]


def read(w, j, logs, observations):
    wave = 12 + w
    folder = ROOT / f'wave{w}'
    with ZipFile(folder / f'results-windows-2022-{j}.zip') as archive:
        lines = archive.read(f'part-{j}.jsonl').splitlines()
        study = archive.read(f'probe-{j}.jsonl').splitlines()
    assert len(lines) == 2688 and len(study) == 3015
    it = map(json.loads, study)
    tag, number, index, *host = next(it)
    assert (tag, number, index) == ('host', wave, j)
    topology(*host)
    fixtures = {}
    for raw in lines[::96]:
        r = json.loads(raw)
        assert host == [r[8], *r[13:16]] and (r[0], r[12]) == (j, wave)
        fixtures[r[9]] = r[1], r[2], r[4], r[10]
    assert len(fixtures) == 28 and fixtures[0] == fixtures[8]
    progress = [s.partition('CROSS061 ')[-1].split() for s in logs if 'CROSS061 ' in s]
    assert len(progress) == 6 and sum('test result: ok. 1 passed' in s for s in logs) == 2
    seed = 61001 + wave*99991 + j*101

    def mix(items):
        nonlocal seed
        for a in range(len(items)-1, 0, -1):
            seed = (6364136223846793005*seed + 1) % (1 << 64)
            b = (seed >> 32) % (a+1)
            items[a], items[b] = items[b], items[a]
        return items

    def design(c):
        if c == 0:
            for i in range(32):
                arms = mix(list(range(8)))
                for offset in mix(list(range(8))):
                    for place in (0, 1, 7, 2, 6, 3, 5, 4):
                        a = arms[(place + offset) % 8]
                        yield [i, (a & 4)*2, (a & 2)*4, 4 + a%2]
        else:
            for i in range(48):
                order = mix([4, 5])
                for m in order + order[::-1]:
                    yield [i, c, c, m]

    for slot, c in enumerate(mix([0] + PAIRS)):
        shape, fields, digest, replay = fixtures[c]
        assert next(it) == ['case', c, digest, replay]
        assert progress[slot] == [str(wave), str(j), str(c), digest]
        size = prod(shape)*fields
        hits = 64*(1 if size <= 4096 else shape[0])
        counts, policies = Counter(), {}
        reference = Policy(0, size)
        for expected in design(c):
            *label, triple = next(it)
            assert label == expected
            _, p, v, m = label
            a, t, b = triple
            key = p, v, m
            reference.check(a, 0)
            reference.check(b, 0)
            if key not in policies:
                policies[key] = Policy(m, size, hits)
            policies[key].check(t, counts[key])
            assert t[19] == 0
            counts[key] += 1
            ref = a[0] + b[0]
            late = 20*t[0] >= 11*ref
            production = 20*(t[0]-t[1]) >= 11*ref
            worker = late and not production and 20*(t[5]+t[8]) >= 11*ref
            both = 10*t[0] >= 11*max(a[0], b[0])
            assert late or not (production or both)
            observations[key].append((j, Fraction(100*(2*t[0]-ref), ref),
                late, production, worker, both, ref, t[8]))
        assert len(counts) == (8 if c == 0 else 2)
        assert set(counts.values()) == {256 if c == 0 else 96}
    assert next(it, None) is None


def summarize(panel, key, records):
    p, v, m = key
    _, overhead, late, production, worker, both, ref, spans = zip(*records)
    assert len(records) == (2560 if p in (0, 8) else 960)
    return dict(panel=panel, producer=p, verifier=v, mode=MODES[m], n=len(records),
                median=float(median(overhead)), p95=float(q(overhead)), late=sum(late),
                production=sum(production), worker=sum(worker),
                handoff=sum(late)-sum(production)-sum(worker), late_both=sum(both),
                solver_us=median(ref)/2000, worker_us=median(spans)/1000)


def factor_rows(w, panel, observations):
    # Hold all four arms in a job together. Equal observations per job and arm.
    rng = Random(610100 + w)
    draws = [[rng.randrange(10) for j in JOBS] for _ in range(4000)]
    for m in (4, 5):
        for index, factor in enumerate(['Producer', 'Verifier']):
            counts, sizes = Counter(), Counter()
            for key, rows in observations.items():
                if key[0] in (0, 8) and key[2] == m:
                    for j, _, late, *_ in rows:
                        counts[j, key[index]] += late
                        sizes[j, key[index]] += 1
            assert len(sizes) == 20 and all(v == 512 for v in sizes.values())
            deltas = [counts[j, 8]-counts[j, 0] for j in JOBS]
            scale = 100/5120
            replicates = sorted(sum(deltas[j] for j in draw) for draw in draws)
            yield dict(panel=panel, mode=MODES[m], factor=factor,
                       delta=sum(deltas)*scale, low=replicates[99]*scale,
                       high=replicates[3899]*scale, wins=sum(d < 0 for d in deltas))


def main():
    cross, targets, effects = [], [], []
    for w in (0, 1):
        panel = 'Windows ' + 'AB'[w]
        meta = json.loads((ROOT/f'wave{w}'/'provenance.json').read_bytes())
        assert (meta['run'], meta['wave'], meta['commit']) == (RUNS[w], 12+w, PIN)
        job_logs = {r['name']: r['lines'] for r in meta['jobs']}
        observations = defaultdict(list)
        for j in JOBS:
            read(w, j, job_logs[f'measure (windows-2022, {j})'], observations)
        assert sum(map(len, observations.values())) == 30080
        for key in sorted(observations):
            row = summarize(panel, key, observations[key])
            if key[0] in (0, 8):
                cross.append(row)
            if key[0] == key[1]:
                targets.append(dict(case=key[0], **row))
        effects.extend(factor_rows(w, panel, observations))
    assert (len(cross), len(targets), len(effects)) == (16, 28, 8)
    data = dict(cross=cross, targets=targets, effects=effects)
    for label, rows in data.items():
        out(label, rows)
    (ROOT/'diagnostics.json').write_text(json.dumps(data, separators=(',', ':'), allow_nan=False)+'\n', encoding='utf8', newline='\n')
    print('Windows crossover and paired test validated on 20 jobs and 60,160 targets.')


if __name__ == '__main__':
    main()
