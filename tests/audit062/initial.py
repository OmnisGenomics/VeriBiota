"""Describe the incomplete first 062 supplemental run.

Only initial/ supplies observations. Log events are retained for all 20 jobs.
Only successful jobs with complete, authenticated archives supply timings.
The initial run has no qualification decision and contributes to no other table.
"""
from collections import Counter, defaultdict
from hashlib import sha256
import json
from pathlib import Path
from zipfile import ZipFile

from crosscheck import CONDITIONS, EXTRA, SIGNATURES, STRESS, Study, ordered_ratios, orders, quantile
from replay import CANDIDATE, ENGINE, FROZEN, JOBS, ORACLE, SYSTEMS, TAPE, out, topology

ROOT = Path(__file__).resolve().parent
INITIAL = ROOT / 'initial'
RUN = 52047169495
STUDY = 'a7d72443b69bad7c44f401a7d48864fccd334db9'
BRANCH = 'perf/veribiota-062-study'
HARNESS = '3c96f536568cd49fa8624376fed20c7c4dd4344456ccf42d79b2a2ae80c284f1'
STEPS = (0, 1, 5, 2, 4, 3)


def progress(job, shard):
    """Check the recorded prefix of each deterministic workload sequence."""
    lines = job['lines']
    extra = [s.partition('EXTRA062 ')[2].split() for s in lines if 'EXTRA062 ' in s]
    soak = [s.partition('SOAK062 ')[2].split() for s in lines if 'SOAK062 ' in s]
    assert len(extra) <= 8 and len(soak) <= 6 and (not soak or len(extra) == 8)
    for slot, (j, c, digest, replay) in enumerate(extra):
        assert (int(j), int(c)) == (shard, 28 + (slot+shard+17*11) % 8)
        assert len(bytes.fromhex(digest)) == len(bytes.fromhex(replay)) == 32
    for slot, (j, c, k, digest, wall) in enumerate(soak):
        arm = (STEPS[slot]+5*shard) % 6
        assert (int(j), int(c), int(k)) == (shard, 22+arm%2, arm//2)
        assert len(bytes.fromhex(digest)) == 32 and int(wall) > 0
    if job['conclusion'] == 'success':
        assert len(extra) == 8 and len(soak) == 6
        assert sum('test result: ok. 1 passed; 0 failed' in s for s in lines) == 2
        reason = ''
    else:
        # Preserve the actual compound assertion. It does not identify which
        # of the competitor counters was zero.
        reasons = [s.partition('Z ')[-1].strip() if 'Z ' in s else s.strip() for s in lines
                   if 'panicked at' in s or 'assertion failed:' in s]
        reason = ' | '.join(reasons) or next((s.strip() for s in lines if 'test result: FAILED' in s), '')
        assert reason, ('No failure details in the archived log', job['name'])
    return extra, soak, reason


def provenance():
    meta = json.loads((INITIAL/'provenance.json').read_bytes())
    assert (meta['run'], meta['wave'], meta['commit']) == (RUN, 17, STUDY)
    jobs = {item['name']: item for item in meta['jobs']}
    names = {f'build ({s})' for s in SYSTEMS} | {f'measure ({s}, {j})' for s in SYSTEMS for j in JOBS}
    assert jobs.keys() == names and len(meta['jobs']) == len({j['id'] for j in jobs.values()}) == 22
    expected = set()
    for system in SYSTEMS:
        build = jobs[f'build ({system})']
        assert build['conclusion'] == 'success'
        logs = '\n'.join(build['lines'])
        assert f'FROZEN {FROZEN}' in logs and f'STUDY062 {HARNESS}' in logs
        assert f'ENGINE061 {ENGINE} {TAPE}' in logs and f'CANDIDATE {CANDIDATE}' in logs
        assert 'ORACLE checked=131072' in logs and ORACLE in logs
        assert 'test result: ok. 132 passed; 0 failed' in logs
        assert 'test result: ok. 1 passed; 0 failed' in logs
        for j in JOBS:
            status = jobs[f'measure ({system}, {j})']['conclusion']
            assert status in ('success', 'failure')
            if status == 'success':
                expected.add(f'results-{system}-{j}')
    assert 0 < len(expected) < 20 and {p.stem for p in INITIAL.glob('*.zip')} == expected
    assert len(meta['artifacts']) == len({a['id'] for a in meta['artifacts']}) == len(expected)
    for a in meta['artifacts']:
        expected.remove(a['name'])
        run = a['workflow_run']
        assert (run['id'], run['head_sha'], run['head_branch']) == (RUN, STUDY, BRANCH)
        assert run['repository_id'] == run['head_repository_id'] == 1093945460
        raw = (INITIAL/(a['name']+'.zip')).read_bytes()
        assert len(raw) == a['size_in_bytes'] and 'sha256:'+sha256(raw).hexdigest() == a['digest']
    assert not expected
    return jobs


def read_completed(path, shard, extra, soak, signatures, pairs, cpu):
    """Accept only the original four-counter load record."""
    with ZipFile(path) as z:
        assert sorted(z.namelist()) == [f'extra-{shard}.jsonl', 'oracle.json', f'soak-{shard}.jsonl']
        assert json.loads(z.read('oracle.json'))['sha256'] == ORACLE
        with z.open(f'soak-{shard}.jsonl') as src:
            records = map(json.loads, src)
            tag, job, *host = next(records)
            assert (tag, job) == ('host', shard)
            topology(*host)
            # Transfer layout and schedules are identical in both harnesses.
            # This fresh decoder consumes only the current initial archive.
            transfer = Study()
            with z.open(f'extra-{shard}.jsonl') as stream:
                transfer.transfer(stream, shard, host, signatures)
            for _, c, digest, replay in extra:
                case = int(c)
                assert signatures[case] == [digest, replay]
                pairs['Transfer', case].extend(transfer.cells['Transfer', case, 5].ratios)
                for k in (2, 5):
                    cpu['Transfer', case, k] += transfer.cpu['Transfer', case, k, shard]

            for step, log in zip(STEPS, soak, strict=True):
                arm = (step + 5*shard) % 6
                tag, case, kind, d, r, elapsed, load, exact, rejected = next(records)
                assert (tag, case, kind) == ('case', 22+arm%2, arm//2)
                assert log == list(map(str, (shard, case, kind, d, elapsed)))
                assert d == r and signatures.setdefault(case, [d, r]) == [d, r]
                pin, used, wall, bursts = load
                assert elapsed > 0 and all(type(x) is int and x >= 0 for x in load)
                if kind:
                    assert pin == host[4-kind] and used > 0 and wall >= elapsed and bursts > 0
                else:
                    assert load == [0]*4
                checked = 33*STRESS[case]
                assert exact == [checked]*3 and rejected == [11]*3
                condition = CONDITIONS[kind]
                seed = 62001 + 7919*shard + 379*arm
                for _, block, order in orders(seed, 16, (0, 2, 4, 5)):
                    calls = {}
                    for mode in order:
                        index, label, outer, samples = next(records)
                        assert (index, label) == (block, mode) and len(samples) == 64
                        billed = 0
                        for pos, x in enumerate(samples):
                            end, tail, cost, status, start, n, span, gap, hits = x
                            assert all(type(v) is int and 0 <= v < 2**64 for v in x)
                            assert end > tail and status == 0 and gap <= cost and (pos%2 or not gap)
                            assert n == (checked if mode else 0) and hits == (64 if mode == 5 else 0)
                            assert start+span <= end+200 and (mode or start == span == 0)
                            billed += cost
                        assert outer >= billed
                        cpu[condition, case, mode] += billed
                        calls[mode] = samples
                    pairs[condition, case].extend((x[0], ref[0]) for x, ref in zip(calls[5], calls[0], strict=True))
            assert next(records, None) is None
    payload = json.dumps(signatures, sort_keys=True, separators=(',', ':')).encode('ascii')
    assert sha256(payload).hexdigest() == SIGNATURES


def describe(panel, count, pairs, cpu):
    for cond in ('Transfer', *CONDITIONS):
        transfer = cond == 'Transfer'
        for case in (EXTRA if transfer else STRESS):
            values = ordered_ratios(pairs[cond, case])
            assert len(values) == count*(96 if transfer else 4096)
            used, baseline = cpu[cond, case, 5], cpu[cond, case, 2]
            yield dict(panel=panel, study='Transfer' if transfer else 'Stress',
                       condition='' if transfer else cond, case=case, mode='Fused',
                       jobs=count, n=len(values), median=float(quantile(values, 50)),
                       p95=float(quantile(values, 95)), cpu_ns=used, immediate_ns=baseline,
                       saving=100*(baseline-used)/baseline if baseline else '')


def main():
    jobs = provenance()
    status, partial, signatures = [], [], {}
    event_digests = {}
    for system, panel in zip(SYSTEMS, ('Linux', 'Windows'), strict=True):
        pairs, cpu, count = defaultdict(list), Counter(), 0
        for j in JOBS:
            job = jobs[f'measure ({system}, {j})']
            extra, soak, reason = progress(job, j)
            # Even a failed job can establish which fixtures it finished.
            for _, case, digest, replay in extra:
                assert event_digests.setdefault(int(case), [digest, replay]) == [digest, replay]
            for _, case, _, digest, _ in soak:
                assert event_digests.setdefault(int(case), [digest, digest]) == [digest, digest]
            archive = ''
            if job['conclusion'] == 'success':
                archive = f'results-{system}-{j}.zip'
                read_completed(INITIAL/archive, j, extra, soak, signatures, pairs, cpu)
                count += 1
            status.append(dict(panel=panel, job=j, job_id=job['id'], conclusion=job['conclusion'],
                               archive=archive, extra_events=len(extra), soak_events=len(soak), failure=reason))
        if count:
            partial.extend(describe(panel, count, pairs, cpu))
    assert len(status) == 20 and event_digests == signatures
    out('initial_jobs', status)
    out('initial_partial', partial)
    print('Initial supplemental run, descriptive only.', sum(bool(r['archive']) for r in status),
          'complete archives for 20 measurements.')


if __name__ == '__main__':
    main()
