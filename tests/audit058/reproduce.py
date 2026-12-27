"""Run the complete offline analysis and independent cross-checks."""
import sys,subprocess
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
if not __debug__:raise RuntimeError("Assertions must be enabled")
def run(script,*args):
    subprocess.run([sys.executable,'-B',script,*args],check=True,cwd=Path(__file__).resolve().parent)
if __name__=='__main__':
    run('primary_delta.py')
    run('worker.py')
    run('replay.py')
    with ThreadPoolExecutor(max_workers=2) as pool:
        a=pool.submit(run,'independent.py','--compare')
        b=pool.submit(run,'inspect_controls.py')
        a.result()
        b.result()
    print('Full replay verified',flush=True)
