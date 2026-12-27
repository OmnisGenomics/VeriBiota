"""Fetch the exact GitHub run archives, validate identities, and retain job summaries."""
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from zipfile import ZipFile
import hashlib, json, os, re, shutil, subprocess, time
from replay import PIN, RUNS
from diagnostics import STUDY, RUN, BRANCH
from initial import STUDY as FIRST, RUN as FIRST_RUN, BRANCH as FIRST_BRANCH
assert os.environ['GITHUB_REPOSITORY'].lower()=='omnisgenomics/veribiota'
out=Path('evidence')
out.mkdir()
for f in ('README.md','plan.md','study.md','soak.rs','prepare.py','fixtures.py','replay.py','independent.py','diagnostics.py',
          'sensitivity.py','matched.py','reproduce.py','crosscheck.py','cpu_breakdown.py',
          'report.html.in','render_check.py','results.py','reference.py','archive.py','initial.py'):
    shutil.copyfile(Path(__file__).with_name(f),out/f)
src=out/'source'
src.mkdir()
for name in ('runtime062-0.yml','runtime062-1.yml','runtime062-2.yml','study062.yml','report062.yml'):
    shutil.copyfile(Path('.github/workflows')/name,src/name)
root=Path('engine/biosim-checks/src')
for rel in ('spatial.rs','spatial/runtime058.rs','spatial/runtime061.rs','spatial/edge32.rs','spatial/edge32/compiled.rs','spatial/edge32/power.rs'):
    shutil.copyfile(root/rel,src/Path(rel).name)

subprocess.run(['python','-B',str(out/'prepare.py'),str(src/'runtime061.rs')],check=True)
spatial=(src/'spatial.rs').read_text(encoding='utf8')
addition='\n#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]\nmod runtime062;\n'
assert spatial.endswith(addition)
(src/'primary_spatial.rs').write_bytes(spatial.removesuffix(addition).encode())

def api(p):
    for t in range(4):
        try:
            return subprocess.check_output(['gh','api','repos/OmnisGenomics/VeriBiota/'+p]+(['--allow-escape-sequences'] if p.endswith('/logs') else []))
        except subprocess.CalledProcessError:
            if t==3:raise
            time.sleep(3*(2**t))

def collect(i,rid):
    folder=out/['wave0','wave1','wave2','study','initial'][i]
    folder.mkdir()
    if i==4:
        import base64
        old=folder/'source'
        old.mkdir()
        for name in ('study.md','prepare.py','soak.rs','study062.yml','fixtures.py'):
            rel=('.github/workflows/' if name.endswith('.yml') else 'tests/audit062/')+name
            data=json.loads(api('contents/'+rel+'?ref='+FIRST))
            (old/name).write_bytes(base64.b64decode(data['content']))
        shutil.copyfile(src/'runtime061.rs',old/'runtime061.rs')
        subprocess.run(['python','-B',str(old/'prepare.py'),str(old/'runtime061.rs')],check=True)
    path=f'actions/runs/{rid}'
    info=json.loads(api(path))
    sha=FIRST if i==4 else STUDY if i==3 else PIN
    assert info['head_sha']==sha and info['conclusion']==('failure' if i==4 else 'success') and info['run_attempt']==1
    assert info['id']==rid and info['head_branch']==(FIRST_BRANCH if i==4 else BRANCH if i==3 else 'perf/veribiota-062')
    jobs=json.loads(api(path+'/jobs?per_page=100'))['jobs']
    assert len(jobs)==22 and all(j['conclusion'] in ('success','failure') if i==4 else j['conclusion']=='success' for j in jobs)
    arts=json.loads(api(path+'/artifacts?per_page=100'))['artifacts']
    pattern=r'results-(ubuntu-24\.04|windows-2022)-[0-9]'
    arts=[a for a in arts if re.fullmatch(pattern,a['name'])]
    assert len(arts)==sum(j['name'].startswith('measure') and j['conclusion']=='success' for j in jobs)
    def get(a):
        data=api(f"actions/artifacts/{a['id']}/zip")
        assert 'sha256:'+hashlib.sha256(data).hexdigest()==a['digest']
        p=folder/(a['name']+'.zip')
        p.write_bytes(data)
        with ZipFile(p) as z:assert z.testzip() is None
        return {k:a[k] for k in ['id','name','digest','size_in_bytes','workflow_run']}
    def log(j):
        lines=api(f"actions/jobs/{j['id']}/logs").decode('utf-8','replace').splitlines()
        lines=[s for s in lines if s.isprintable() and re.search(r'Z (VB061 |ENGINE061 |STUDY062 |LOAD062 |SOAK062 |EXTRA062 |ORACLE |CANDIDATE |RATIONAL |FROZEN |test result: |thread .*panicked at |assertion failed: )',s)]
        assert lines
        return dict(name=j['name'],id=j['id'],conclusion=j['conclusion'],lines=lines)
    with ThreadPoolExecutor(5) as pool:
        manifest=list(pool.map(get,arts))
        logs=list(pool.map(log,jobs))
    meta=dict(commit=sha,run=rid,artifacts=manifest,jobs=logs)
    meta['wave']=17 if i==4 else 14+i
    (folder/'provenance.json').write_text(json.dumps(meta,indent=2)+'\n')
    print('Verified',rid,len(manifest),'original archives',len(jobs),'jobs',flush=True)

for i,rid in enumerate([*RUNS,RUN,FIRST_RUN]):collect(i,rid)
