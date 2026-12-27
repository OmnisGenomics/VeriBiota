"""Regenerate 060 scores and report offline from the 62 archived runner outputs."""
from pathlib import Path
import csv,json,sys,subprocess
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
from replay import CANDIDATE,TESTS
from diagnostics import CODE,TAPE
from isolated import evaluate
if not __debug__:raise RuntimeError('Enable assertions')
ROOT=Path(__file__).resolve().parent
def run(script,*args):
    subprocess.run([sys.executable,'-B',script,*args],cwd=ROOT,check=True)
def main():
    for name,digest in (('runtime058.rs',CANDIDATE),('runtime060.rs',CODE),('compiled.rs',TAPE)):
        data=(ROOT/'source'/name).read_text(encoding='utf8')
        assert sha256(data.encode()).hexdigest()==digest
    with ThreadPoolExecutor(max_workers=2) as pool:
        a=pool.submit(run,'replay.py')
        b=pool.submit(run,'diagnostics.py')
        a.result()
        b.result()
        a=pool.submit(run,'independent.py','--compare')
        b=pool.submit(run,'crosscheck.py')
        b.result()
        run('cpu_breakdown.py')
        a.result()
    run('sensitivity.py')
    obj=json.loads((ROOT/'primary.json').read_bytes())
    obj['tests']=TESTS
    for key in ('cpu_jobs','cpu_groups','cpu_sensitivity'):
        with (ROOT/(key+'.csv')).open(newline='',encoding='utf8') as src:obj[key]=list(csv.DictReader(src))
    obj.update(json.loads((ROOT/'diagnostics.json').read_bytes()))
    obj.update(evaluate(obj['transfer']))
    for key in ('solver_sensitivity','focus_by_os'):
        with (ROOT/(key+'.csv')).open(newline='',encoding='utf8') as src:obj[key]=list(csv.DictReader(src))
    template=(ROOT/'report.html.in').read_text(encoding='utf8')
    assert template.count('__DATA__')==1
    page=template.replace('__DATA__',json.dumps(obj,separators=(',',':'),allow_nan=False).replace('</','<\\/'))
    (ROOT/'VERIBIOTA-060.html').write_bytes(page.encode('utf8'))
    print('Offline replay and independent checks passed.',flush=True)
if __name__=='__main__':main()
