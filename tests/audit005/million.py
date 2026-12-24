"""One million unique inputs, original exact oracle, platform-neutral binary verdicts."""
from pathlib import Path
import hashlib, json, sys

def fingerprint(path):
    print("SHA",path,hashlib.sha256(Path(path).read_bytes()).hexdigest())

if sys.argv[1]=="generate":
    src=Path("tests/audit003/reference.py").read_text().split("if sys.argv")[0]
    assert src.count("300032027")==1 and src.count("len(seen) < 10000:")==1
    ns={}
    exec(src.replace("300032027","500052029").replace("len(seen) < 10000:","len(seen) < 100000:"),ns)
    seen=set()
    counts={}
    with open("cases","wb") as output, open("oracle.bin","wb") as truth:
        for j in ns["generate"]():
            group=j.pop("group")
            data=json.dumps(j,sort_keys=True,separators=(",",":")).encode()
            identity=hashlib.sha256(data).digest()
            assert identity not in seen
            seen.add(identity)
            output.write(data+b"\n")
            bad=any(list(ns["failed"](j)))
            truth.write(bytes([bad]))
            counts.setdefault(group,[0,0])[int(bad)]+=1
    assert len(seen)==1000000 and len(counts)==10 and all(sum(v)==100000 for v in counts.values())
    print("DISTRIBUTION",json.dumps(counts))
    fingerprint("cases")
    fingerprint("oracle.bin")
else:
    truth=Path("oracle.bin").read_bytes()
    assert len(truth)==1000000
    for engine in ["rust","lean"]:
        streams=[bytearray(),bytearray()]
        with open(engine+".out","rb") as f:
            for line in f:
                a,b,*rest=line.split()
                assert rest==[] if engine=="rust" else rest in ([b"1"],[b"2"])
                for s,x in zip(streams,(a,b)):
                    assert x in (b"true",b"false")
                    s.append(int(x==b"true"))
        for k,s in enumerate(streams):
            assert len(s)==len(truth)
            name=engine+str(k)+".bin"
            Path(name).write_bytes(s)
            fingerprint(name)
            print("SCORE",name,"FA",sum(x<y for x,y in zip(s,truth)),"FR",sum(x>y for x,y in zip(s,truth)))
    assert all(p.read_bytes()==truth for p in Path(".").glob("*.bin"))
