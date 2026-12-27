"""Fetch the exact GitHub run archives, validate identities, and retain job summaries."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from zipfile import ZipFile
import hashlib, json, os, re, shutil, subprocess, time
from replay import PIN, RUNS
from diagnostics import PIN_D, RUN_D
from isolated import PIN_I, RUN_I

assert os.environ['GITHUB_REPOSITORY'].lower()=='omnisgenomics/veribiota'
out=Path('evidence')
out.mkdir()
for f in ('README.md','plan.md','diagnostic.md','isolation.md','isolated.py','replay.py','independent.py',
          'diagnostics.py','sensitivity.py','reproduce.py','crosscheck.py','cpu_breakdown.py','report.html.in','render_check.py'):
    shutil.copyfile(Path(__file__).with_name(f),out/f)
src=out/'source'
src.mkdir()
for name in ('runtime060-0.yml','runtime060-1.yml','study060.yml','isolate060.yml'):
    shutil.copyfile(Path('.github/workflows')/name,src/name)
root=Path('engine/biosim-checks/src')
for rel in ('spatial.rs','spatial/runtime058.rs','spatial/runtime060/isolation.rs','spatial/edge32.rs','spatial/edge32/compiled.rs'):
    shutil.copyfile(root/rel,src/Path(rel).name)

control=(root/'spatial/runtime060.rs').read_bytes()
assert control.endswith(b'\nmod isolation;\n')
(src/'runtime_control.rs').write_bytes(control)
(src/'runtime060.rs').write_bytes(control.removesuffix(b'\nmod isolation;\n'))
def api(p):
    for t in range(4):
        try:
            return subprocess.check_output(['gh','api','repos/OmnisGenomics/VeriBiota/'+p]+(['--allow-escape-sequences'] if p.endswith('/logs') else []))
        except subprocess.CalledProcessError:
            if t==3:raise
            time.sleep(3*(2**t))

def collect(i,rid):
    folder=out/['wave0','wave1','diag','iso'][i]
    folder.mkdir()
    path=f'actions/runs/{rid}'
    info=json.loads(api(path))
    sha=PIN if i<2 else PIN_D if i==2 else PIN_I
    assert info['head_sha']==sha and info['conclusion']=='success' and info['run_attempt']==1
    assert info['head_branch']==('perf/veribiota-060' if i<2 else 'perf/veribiota-060-study' if i==2 else 'perf/veribiota-060-isolated')
    jobs=json.loads(api(path+'/jobs?per_page=100'))['jobs']
    assert len(jobs)==(22 if i<3 else 2) and all(j['conclusion']=='success' for j in jobs)
    arts=json.loads(api(path+'/artifacts?per_page=100'))['artifacts']
    pattern=r'results-(ubuntu-24\.04|windows-2022)-\d' if i<2 else r'study-(ubuntu-24\.04|windows-2022)-1[01]-[0-4]'
    if i==3:pattern=r'complete-(ubuntu-24\.04|windows-2022)'
    arts=[a for a in arts if re.fullmatch(pattern,a['name'])]
    assert len(arts)==(20 if i<3 else 2)
    def get(a):
        data=api(f"actions/artifacts/{a['id']}/zip")
        assert 'sha256:'+hashlib.sha256(data).hexdigest()==a['digest']
        p=folder/(a['name']+'.zip')
        p.write_bytes(data)
        with ZipFile(p) as z:assert z.testzip() is None
        return {k:a[k] for k in ['id','name','digest','size_in_bytes','workflow_run']}
    def log(j):
        lines=api(f"actions/jobs/{j['id']}/logs").decode('utf-8','replace').splitlines()
        lines=[s for s in lines if s.isprintable() and re.search(r'Z (VB058 |VB060 |ISOLATED060 |READY060 |STUDY060 |SCHEDULE059 |ORACLE |CANDIDATE |RATIONAL |FROZEN |test result: )',s)]
        assert lines
        return dict(name=j['name'],id=j['id'],conclusion=j['conclusion'],lines=lines)
    with ThreadPoolExecutor(5) as pool:
        manifest=list(pool.map(get,arts))
        logs=list(pool.map(log,jobs))
    meta=dict(commit=sha,run=rid,artifacts=manifest,jobs=logs)
    if i<2:meta['wave']=10+i
    (folder/'provenance.json').write_text(json.dumps(meta,indent=2)+'\n')
    print('Verified',rid,len(manifest),'original archives',len(jobs),'jobs',flush=True)

for i,rid in enumerate([*RUNS,RUN_D,RUN_I]):collect(i,rid)
