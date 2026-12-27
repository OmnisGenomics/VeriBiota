"""Supplemental crossover order check on one Windows guest."""
import os,subprocess
from pathlib import Path
program=str(Path("runtime055.exe").resolve())
for step,(wave,shard) in enumerate(((8,0),(9,0),(9,1),(8,1))):
    for turn in range(2):
        reverse=(step+turn)%2
        print("ORDER059",wave,shard,reverse,flush=True)
        env=dict(os.environ,WAVE=str(wave),SHARD=str(shard),ORDER59=str(reverse))
        subprocess.run([program,"--ignored","--exact","spatial::runtime059::bracket059","--nocapture"],env=env,check=True)
        path=Path(f"probe-{wave}-{shard}.jsonl")
        path.rename(f"order-{wave}-{shard}-{reverse}.jsonl")
