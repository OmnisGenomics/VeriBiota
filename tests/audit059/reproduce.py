"""Recreate the report from the distribution's raw files. No network access."""
import csv,json,subprocess,sys
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
if not __debug__: raise RuntimeError("Enable assertions")
from controls import ORDER_RUN,enforce,crossover

ROOT=Path(__file__).resolve().parent
def run(script,*args):
    subprocess.run([sys.executable,'-B',script,*args],cwd=ROOT,check=True)
def main():
    enforce()
    with ThreadPoolExecutor(max_workers=2) as pool:
        a=pool.submit(run,'replay.py')
        b=pool.submit(run,'diagnostics.py')
        order=crossover()
        a.result()
        b.result()
        a=pool.submit(run,'independent.py','--compare')
        b=pool.submit(run,'crosscheck.py')
        a.result()
        b.result()
    run('cpu_breakdown.py')
    data=json.loads((ROOT/'primary.json').read_bytes())
    for key in ('cpu_jobs','cpu_groups','cpu_sensitivity'):
        with (ROOT/(key+'.csv')).open(newline='',encoding='utf8') as src:
            data[key]=list(csv.DictReader(src))
    data.update(json.loads((ROOT/'diagnostics.json').read_bytes()))
    data.update(orderRun=ORDER_RUN,crossover=order)
    template=(ROOT/'report.html.in').read_text(encoding='utf8')
    assert template.count('__DATA__')==1
    report=template.replace('__DATA__',json.dumps(data,separators=(',',':'),allow_nan=False).replace('</','<\\/'))
    (ROOT/'VERIBIOTA-059.html').write_bytes(report.encode('utf-8'))
    print('Offline replay and independent checks passed.',flush=True)
if __name__=='__main__':main()
