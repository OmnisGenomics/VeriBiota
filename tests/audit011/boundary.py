"""Directed MPFR truth for one million tiny separations, no reference floats in Rust."""
import math
from pathlib import Path
import random
import gmpy2 as g

rng = random.Random(110011)
g.get_context().precision = 1536
down = g.context(precision=1536, round=g.RoundDown)
up = g.context(precision=1536, round=g.RoundUp)
truth = bytearray()

with open("boundary.txt","wb") as out:
    for group in range(7):
        seen = set()
        for i in range(320000 if group < 3 else 10000):
            # Non-square roots with thresholds around the rounded root.
            if group < 3:
                e = rng.randint(*[(140,190),(270,430),(550,940)][group])
                a = math.ldexp(rng.uniform(1,2),-e)
                x = g.mpfr(a)
                k = float(g.sqrt(x))
                if i%3:
                    k = math.nextafter(k,math.inf if i%3==1 else -math.inf)
                rhs = g.mpfr(k)
                fn,arg = g.sqrt,x
            else:
                # Terms separated by O(x^2) or O(x^3). All rhs operations
                # here are dyadic and fit exactly in the reference precision.
                e = rng.randint(72,308 if group==5 else 470)
                a = math.ldexp(rng.uniform(1,2),-e)
                x = g.mpfr(a)
                k = float(i%2)
                if group == 3:
                    fn,arg,rhs = g.exp,x,1+x+k*x*x
                elif group == 4:
                    fn,arg,rhs = g.log,1+x,x-k*x*x
                elif group == 5:
                    fn,arg,rhs = g.sin,x,x-k*x*x*x
                else:
                    fn,arg,rhs = g.cos,x,1-k*x*x
            assert a not in seen
            seen.add(a)
            with down:
                lo = fn(arg)
            with up:
                hi = fn(arg)
            assert hi < rhs or lo >= rhs
            truth.append(int(lo>=rhs))
            out.write(f"{a} {k}\n".encode())
assert len(truth)==1000000
Path("oracle.bin").write_bytes(truth)
print("BOUNDARY invalid",sum(truth))
