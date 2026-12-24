"""Fixed-seed finite binary64 stress cases. Write identical little-endian inputs."""
from fractions import Fraction as F
import math
import random
import struct
import sys
from pathlib import Path

rng = random.Random(130013)
limits = [F(1),F(2),F(1,10),F(10000),F(1,3)]
truth = bytearray()
def scaled(lo,hi):
    return math.ldexp(rng.uniform(1,2),rng.randint(lo,hi))*rng.choice([-1,1])

with open("inputs","wb") as out:
    for g in range(10):
        seen = set()
        while len(seen)<100000:
            i = len(seen)
            if g < 5:
                radius = math.sqrt(float(limits[g]))
                x = rng.choice([-radius,radius])
                y = scaled(-1022,-62)
                if i%5 == 1:
                    x = math.nextafter(x,math.inf)
                elif i%5 == 2:
                    x = math.nextafter(x,-math.inf)
                elif i%5 == 3:
                    x,y = scaled(-1074,1023),scaled(-1074,1023)
                elif i%5 == 4:
                    y = rng.uniform(-3,3)*radius
                z,k = 0.,0.
                ok = (F(x)-F(y))**2 <= limits[g]
            else:
                x,y,z = (scaled(-80,80) for _ in range(3))
                if g == 5:
                    x = scaled(54,1023)
                    z = x
                    value = F(x)+F(y)-F(z)
                elif g == 6:
                    if i%4==0:
                        x,y = scaled(600,1023),scaled(500,1023)
                    value = F(x)*F(y)+F(z)
                elif g == 7:
                    if i%4==0:
                        z = scaled(-1074,-1000)
                    value = (F(x)-F(y))/F(z)
                elif g == 8:
                    if i%3==0:
                        x,y = scaled(-1074,-600),scaled(-1074,-600)
                    value = (F(x)+F(y))**2
                else:
                    value = abs(F(x)-F(y))*F(1,10)+F(z)/3
                try:
                    k=float(value)
                except OverflowError:
                    k=math.copysign(sys.float_info.max,1 if value>0 else -1)
                if i%4==1:
                    k=math.nextafter(k,0.)
                elif i%4==2:
                    k=math.nextafter(k,math.inf if k<0 else -math.inf)
                elif i%4==3:
                    k=scaled(-100,100)
                ok=value<=F(k)
            record=struct.pack("<dddd",x,y,z,k)
            if record in seen:
                continue
            seen.add(record)
            out.write(record)
            truth.append(int(not ok))
assert len(truth)==1000000
Path("oracle.bin").write_bytes(truth)
print("MILLION reference invalid",sum(truth))
