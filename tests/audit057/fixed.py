"""Use one Windows job for all schedules with shard-matched order reversal."""
import os,subprocess
for shard in range(10):
    for wave in ([4,5] if shard%2==0 else [5,4]):
        subprocess.run(['./bracket057.exe','--ignored','--exact','spatial::runtime055::bracket057','--nocapture'],check=True,env=dict(os.environ,WAVE=str(wave),SHARD=str(shard)))
