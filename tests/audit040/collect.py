"""Fetch immutable public Actions evidence. Rerun report.py offline after collection."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import hashlib,json,re,subprocess,time
repo='OmnisGenomics/VeriBiota'
commit='1fa61b39ec119ddd05c2173cab97d73b4e798eb7'
runs=[51897923493,51897923510]
def api(route):
    for trial in range(4):
        command=['gh','api',f'repos/{repo}/actions/'+route]
        # Capture colored test output only in memory. Never emit raw logs.
        if route.endswith('/logs'):
            command.append('--allow-escape-sequences')
        result=subprocess.run(command,stdout=subprocess.PIPE,timeout=90)
        if result.returncode==0:return result.stdout
        time.sleep(4)
    raise RuntimeError(route)
def fetch(item):
    path,identifier,expected=item
    content=api(f'artifacts/{identifier}/zip')
    assert 'sha256:'+hashlib.sha256(content).hexdigest()==expected
    Path(path).write_bytes(content)
def log(item):
    name,identifier=item
    output=api(f'jobs/{identifier}/logs').decode('utf8','replace').splitlines()
    clean=[re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]','',x) for x in output]
    lines=[''.join(c for c in x if c.isprintable()) for x in clean if any(t in x for t in ('test result:','ORACLE checked=','RATIONAL ','VB040 '))]
    return name,dict(id=identifier,lines=lines)
if __name__=='__main__':
    fetch(('frozen039.zip',17892495247,'sha256:938663b04c752e4f9f98adf103a32875b7e72d89d0a7b5aecdf84cd02da6391c'))
    for wave,rid in enumerate(runs):
        directory=Path('AB'[wave])
        directory.mkdir(exist_ok=True)
        while True:
            run=json.loads(api(f'runs/{rid}'))
            assert run['head_sha']==commit and run['run_attempt']==1
            if run['status']=='completed':break
            print('Waiting for suite',rid,run['status'])
            time.sleep(30)
        assert run['conclusion']=='success'
        jobs=json.loads(api(f'runs/{rid}/jobs?per_page=100'))['jobs']
        assert len(jobs)==22 and all(x['conclusion']=='success' for x in jobs)
        artifacts=json.loads(api(f'runs/{rid}/artifacts?per_page=100'))['artifacts']
        meta={a['name']:[a['id'],a['digest']] for a in artifacts if a['name'].startswith('results-')}
        assert len(meta)==20
        tasks=[(directory/f'results-{os}-{j}.zip',*meta[f'results-{os}-{j}']) for os in ['ubuntu-24.04','windows-2022'] for j in range(10)]
        with ThreadPoolExecutor(max_workers=4) as pool:
            list(pool.map(fetch,tasks))
            logs=dict(pool.map(log,[(j['name'],j['id']) for j in jobs]))
        (directory/'metadata.json').write_text(json.dumps(dict(commit=commit,run=rid,archives=meta,jobs=logs),indent=2))
        print('Verified archive digests for',rid)
