"""MPFR directed rounding at exact binary64 inputs. No production arithmetic shared."""
import hashlib
import math
import random
import sys
from pathlib import Path
import gmpy2 as g

if sys.argv[1] == "score":
    truth = Path("reference.bin").read_bytes()
    results = Path("verdicts.bin").read_bytes()
    assert len(truth) == len(results) == 1000000
    assert set(results) <= {0,1,2}
    fa = sum(a == 1 and b == 0 for a,b in zip(truth,results))
    fr = sum(a == 0 and b == 1 for a,b in zip(truth,results))
    print("MILLION invalid", sum(truth), "FA", fa, "FR", fr, "indeterminate", results.count(2))
    assert results == truth
    sys.exit()

rng = random.Random(1000100010)
g.get_context().precision = 256
down = g.context(precision=256,round=g.RoundDown)
up = g.context(precision=256,round=g.RoundUp)
truth = bytearray()
funcs = [g.exp,g.log,g.sin,g.cos,g.sqrt,lambda x:x**g.mpfr("0.5"),
         lambda x:x**g.mpfr("1.5"),lambda x:x**g.mpfr("-0.25")]
with open("thresholds","wb") as out:
    for i,f in enumerate(funcs):
        seen = set()
        for j in range(125000):
            a = rng.uniform(-12,12) if i == 0 else (
                rng.uniform(-80,80) if i in (2,3) else math.ldexp(rng.uniform(1,2),rng.randrange(-12,12)))
            assert a not in seen
            seen.add(a)
            x = g.mpfr(a)
            with down:
                lo = f(x)
            with up:
                hi = f(x)
            k = float(lo)
            if j%3:
                k = math.nextafter(k, math.inf if j%3==1 else -math.inf)
            assert hi < k or lo >= k
            truth.append(int(lo>=k))
            out.write(f"{a} {k}\n".encode())
Path("reference.bin").write_bytes(truth)
print("INPUT",hashlib.sha256(Path("thresholds").read_bytes()).hexdigest())
