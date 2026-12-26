"""Independent exact-rational reference. Python 3.10+."""
import math,struct,hashlib,json
from fractions import Fraction
from collections import Counter
from pathlib import Path

def bits(x):
    return struct.pack('<d',x)

def nearest(v):
    try: return float(v)
    except OverflowError: return math.inf

def staged(x,n):
    if n==1: return x
    half=staged(x,n//2)
    if math.isinf(half): return half
    y=nearest(Fraction(half)**2)
    if n%2 and math.isfinite(y): y=nearest(Fraction(y)*Fraction(x))
    return y

def sample():
    state=0x0341105773
    while True:
        state=(6364136223846793005*state+1442695040888963407)%(1<<64)
        yield state
stream=sample()
counts=Counter()
hist=[]
with open("vectors.bin","wb") as f:
    for n in range(1,33):
        xs=[0.,-0.,1.,-1.,math.nextafter(1.,0.),math.nextafter(1.,2.)]
        for e in [-1074,-1022,-537,-512,-256,-128,-64,-32,-1,0,1,32,64,128,256,512,1023]:
            x=math.ldexp(1.,e)
            for y in [math.nextafter(x,0.),x,math.nextafter(x,math.inf)]:
                xs.extend([y,-y])
        xs.extend([float.fromhex("0x1.fffffffffffffp1023"),-float.fromhex("0x1.fffffffffffffp1023")])
        while len(xs)<4096:
            r=next(stream)
            if len(xs)<1024: x=struct.unpack('<d',struct.pack('<Q',r))[0]
            elif len(xs)<2048: x=1.+(r%2049-1024)*2.**-52
            else: x=(r>>11)*2.**-51-2.
            if math.isfinite(x): xs.append(x)
        stats=Counter()
        for start in range(0,len(xs),64):
            chunk=xs[start:start+64]
            f.write(b''.join(map(bits,chunk)))
            for x in chunk:
                sign=math.copysign(1.,x) if n%2 else 1.
                y=sign*staged(abs(x),n)
                exact=sign*nearest(Fraction(abs(x))**n)
                stats["total"]+=1
                if bits(exact)!=bits(y): stats["single_round_differences"]+=1
                if math.isinf(y): stats["overflow"]+=1
                elif y==0. and x!=0.: stats["rounded_to_zero"]+=1
                elif 0.<abs(y)<2.**-1022: stats["subnormal"]+=1
                if 0.25<=y<=4.:stats["unsubstituted_pole_lanes"]+=1
                f.write(bits(y))
        hist.append(dict(exponent=n,**stats))
        counts.update(stats)
summary=dict(counts=counts,by_power=hist,sha256=hashlib.sha256(Path('vectors.bin').read_bytes()).hexdigest())
Path('oracle.json').write_text(json.dumps(summary,indent=2))
print('RATIONAL',dict(counts),summary['sha256'])
