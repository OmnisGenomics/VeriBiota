"""Collect and authenticate the pinned Actions archives. Runs only in the report workflow."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from zipfile import ZipFile
import hashlib, json, os, re, shutil, subprocess
from replay import PIN, RUNS, CONTROL_RUN
from controls import ORDER_RUN, ORDER_COMMIT

assert os.environ['GITHUB_REPOSITORY'].lower()=='omnisgenomics/veribiota'
out=Path('evidence')
out.mkdir()
for f in ('README.md','plan.md','crossover.md','leads.json','replay.py','independent.py',
          'diagnostics.py','controls.py','reproduce.py','crosscheck.py','cpu_breakdown.py','report.html.in','render_check.py'):
    shutil.copyfile(Path(__file__).with_name(f),out/f)

def api(p):
    return subprocess.check_output(['gh','api','repos/OmnisGenomics/VeriBiota/'+p]+(['--allow-escape-sequences'] if p.endswith('/logs') else []))

def collect(i,rid):
    prefix=['wave0','wave1','fixed','crossover'][i]
    folder=out/prefix if i<2 else out
    folder.mkdir(exist_ok=True)
    path=f'actions/runs/{rid}'
    info=json.loads(api(path))
    sha=PIN if i<3 else ORDER_COMMIT
    assert info['head_sha']==sha and info['conclusion']=='success' and info['run_attempt']==1
    assert info['head_branch']==('perf/veribiota-059' if i<3 else 'perf/veribiota-059-order')
    jobs=json.loads(api(path+'/jobs?per_page=100'))['jobs']
    assert len(jobs)==(22 if i<2 else 1) and all(j['conclusion']=='success' for j in jobs)
    arts=json.loads(api(path+'/artifacts?per_page=100'))['artifacts']
    pattern=r'(results-(ubuntu-24\.04|windows-2022)-\d|diagnostic-\d)' if i<2 else prefix
    arts=[a for a in arts if re.fullmatch(pattern,a['name'])]
    assert len(arts)==(30 if i<2 else 1)
    def get(a):
        data=api(f"actions/artifacts/{a['id']}/zip")
        assert 'sha256:'+hashlib.sha256(data).hexdigest()==a['digest']
        p=folder/(a['name']+'.zip')
        p.write_bytes(data)
        with ZipFile(p) as z:assert z.testzip() is None
        return {k:a[k] for k in ['id','name','digest','size_in_bytes','workflow_run']}
    def log(j):
        lines=api(f"actions/jobs/{j['id']}/logs").decode('utf-8','replace').splitlines()
        lines=[s for s in lines if s.isprintable() and re.search(r'Z (VB058 |PROBE059 |SCHEDULE059 |FIXED059 |ORDER059 |ORACLE |CANDIDATE |RATIONAL |FROZEN |test result: )',s)]
        assert lines
        return dict(name=j['name'],id=j['id'],conclusion=j['conclusion'],lines=lines)
    with ThreadPoolExecutor(5) as pool:
        manifest=list(pool.map(get,arts))
        logs=list(pool.map(log,jobs))
    meta=dict(commit=sha,run=rid,artifacts=manifest,jobs=logs)
    if i<2:meta['wave']=8+i
    dest=folder/('provenance.json' if i<2 else prefix+'.json')
    dest.write_text(json.dumps(meta,indent=2)+'\n')
    print('Verified',rid,len(manifest),'original archives',len(jobs),'jobs',flush=True)
for i,rid in enumerate([*RUNS,CONTROL_RUN,ORDER_RUN]):
    collect(i,rid)
