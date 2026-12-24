"""Exercise the built dynamic library with an independent scalar RK2 reference."""
import ctypes as c
import json
import random
import sys
from pathlib import Path

dll = 'biosim_checks.dll' if sys.platform == 'win32' else 'libbiosim_checks.so'
lib = c.CDLL(str(Path('target/release', dll).resolve()))
P, Z = c.c_void_p, c.c_size_t
new = lib.veribiota_spatial_new
new.argtypes, new.restype = [c.c_char_p, Z], P
verify = lib.veribiota_spatial_verify
verify.argtypes, verify.restype = [P, P, P, Z], c.c_int
free = lib.veribiota_spatial_free
free.argtypes, free.restype = [P], None
assert __debug__
rng = random.Random(1601)
total = 0
for trial in range(128):
    start = [rng.random()+0.25 for _ in range(8)]
    k = rng.random()
    power = 1+trial%4
    model = dict(version=1, shape=[2]*3, spacing=[1]*3, endpoint=True,
                 volumes={'box':1}, labels=[1]*8, interfaces={},
                 species=[dict(name='x', domain='box', initial=start, diffusion=0)],
                 parameters=dict(k=k, unit=1),
                 reactions=[dict(domain='box', changes={'x':-1}, reversible=False,
                                 formula=f'k*x^{power}/(unit+x^{power})')],
                 times=[i/64 for i in range(17)], max_step=1/64)
    def step(x):
        return x - k*x**power/(1+x**power)/64
    h = start.copy()
    for _ in range(16):
        h.extend([(x+step(step(x)))/2 for x in h[-8:]])
    a = (c.c_double*len(h))(*h)
    ptr, length = P(c.addressof(a)), Z(len(a))
    for cache in (False,True):
        data=json.dumps(dict(model,cache_reference=cache)).encode()
        p=new(data,len(data))
        assert p
        try:
            assert verify(p,c.byref(ptr),c.byref(length),1)==0
            for i,x in enumerate(h):
                a[i]=x+1e-7
                assert verify(p,c.byref(ptr),c.byref(length),1)==2
                a[i]=x
                total+=1
        finally:
            free(p)
print('256 clean trajectories checked, mutations rejected:', total)
