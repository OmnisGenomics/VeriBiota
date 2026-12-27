"""Execute the same schedules on one Windows VM with alternating suite order."""
import os,subprocess
from pathlib import Path
for j in range(10):
    for wave in ((8,9) if j%2==0 else (9,8)):
        print('FIXED059',wave,j,flush=True)
        env=dict(os.environ,WAVE=str(wave),SHARD=str(j))
        subprocess.run([str(Path("runtime055.exe").resolve()),"--ignored","--exact","spatial::runtime059::bracket059","--nocapture"],env=env,check=True)
        assert Path(f"probe-{wave}-{j}.jsonl").stat().st_size>0
