"""Disjoint 1M holdout. Run after both prior sets."""
from pathlib import Path
import hashlib, json
from collections import Counter

def key(j):
    return hashlib.sha256(json.dumps([j["species"],j["state"],j["checks"]],sort_keys=True).encode()).digest()

src=Path("tests/audit003/reference.py").read_text().split("if sys.argv")[0]
old=set()
with open("cases","rb") as frozen:
    for line in frozen:
        old.add(key(json.loads(line)))
with open("first","rb") as frozen:
    for line in frozen:
        old.add(key(json.loads(line)))
assert len(old)==2000000
src=src.replace("300032027","700072031").replace("len(seen) < 10000:","len(seen) < 100000:")
ns={"old":old,"digest":key}
exec(src.replace("if key in seen:", "if key in seen or digest(dict(species=names,state=[state[n] for n in names],checks=checks)) in old:"),ns)
seen=set()
counts=Counter()
with open("cases","wb") as output, open("oracle.bin","wb") as truth:
    for j in ns["generate"]():
        group=j.pop("group")
        assert key(j) not in old
        data=json.dumps(j,sort_keys=True,separators=(",",":")).encode()
        seen.add(hashlib.sha256(data).digest())
        output.write(data+b"\n")
        bad=any(list(ns["failed"](j)))
        truth.write(bytes([bad]))
        counts[group]+=1
assert len(seen)==1000000 and len(counts)==10 and min(counts.values())==100000
