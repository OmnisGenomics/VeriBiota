"""Save the original ZIPs, public artifact metadata and relevant job log lines."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import hashlib,json,os,re,shutil,subprocess
from zipfile import ZipFile

assert os.environ['GITHUB_REPOSITORY'].lower()=='omnisgenomics/veribiota'
pin='d76ead0e6f9be813605e4d906c91657ebe6b4fe0'
root=Path('evidence')
root.mkdir()
for f in ('replay.py','render_check.py','report.html.in','plan.md','README.md','independent.py','inspect_controls.py','primary_delta.py','worker.py','reproduce.py'):
    shutil.copyfile(Path(__file__).with_name(f),root/f)

def api(s):
    return subprocess.check_output(['gh','api','repos/OmnisGenomics/VeriBiota/'+s]+(['--allow-escape-sequences'] if s.endswith('/logs') else []))
def save(path,data):
    path.write_text(json.dumps(data,indent=2)+'\n')

def capture(i):
    folder=root/('wave'+str(i))
    folder.mkdir()
    run=[52034555965,52034556041][i]
    path=f'actions/runs/{run}'
    info=json.loads(api(path))
    assert info['head_sha']==pin and info['conclusion']=='success' and info['run_attempt']==1
    assert info['head_branch']=='perf/veribiota-058'
    jobs=json.loads(api(path+'/jobs?per_page=100'))['jobs']
    assert len(jobs)==22 and all(j['conclusion']=='success' for j in jobs)
    arts=json.loads(api(path+'/artifacts?per_page=100'))['artifacts']
    arts=[a for a in arts if re.fullmatch(r'(results-(ubuntu-24\.04|windows-2022)-\d|diagnostic-\d)',a['name'])]
    assert len(arts)==30
    def get(a):
        data=api('actions/artifacts/'+str(a['id'])+'/zip')
        assert 'sha256:'+hashlib.sha256(data).hexdigest()==a['digest']
        p=folder/(a['name']+'.zip')
        p.write_bytes(data)
        with ZipFile(p) as z:assert z.testzip() is None
        return {k:a[k] for k in ['id','name','digest','size_in_bytes','workflow_run']}
    def log(j):
        lines=api(f"actions/jobs/{j['id']}/logs").decode('utf-8','replace').splitlines()
        lines=[s for s in lines if s.isprintable() and re.search(r'Z (VB058 |PROBE058 |ORACLE |CANDIDATE |RATIONAL |FROZEN |test result: )',s)]
        assert lines
        return dict(name=j['name'],id=j['id'],conclusion=j['conclusion'],lines=lines)
    with ThreadPoolExecutor(5) as pool:
        manifest=list(pool.map(get,arts))
        logs=list(pool.map(log,jobs))
    save(folder/'provenance.json',dict(commit=pin,run=run,wave=i+6,artifacts=manifest,jobs=logs))
    print('Pinned run',run,'verified',len(manifest),'archives',len(jobs),'jobs',flush=True)

for i in [0,1]:capture(i)
