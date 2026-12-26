import json, shutil, subprocess, pathlib
p = subprocess.run(['cargo','test','--lib','--release','--locked','--no-run','--message-format=json-render-diagnostics'],stdout=subprocess.PIPE,check=True)
bins = [x['executable'] for x in map(json.loads,p.stdout.splitlines()) if x.get('executable')]
assert len(bins)==1
exe = pathlib.Path(bins[0])
shutil.copy2(exe,'runtime036'+exe.suffix)
