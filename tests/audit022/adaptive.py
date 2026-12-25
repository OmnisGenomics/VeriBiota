"""Exercise the native producer ABI with no solver or callback dependency."""
import ctypes as c
import json
import sys
from pathlib import Path

dll = 'biosim_checks.dll' if sys.platform == 'win32' else 'libbiosim_checks.so'
lib = c.CDLL(str(Path('target/release', dll).resolve()))
P, Z = c.c_void_p, c.c_size_t
def bind(name, result, *args):
    f = getattr(lib,'veribiota_worker_'+name)
    f.argtypes, f.restype = args, result
    return f

new = bind('new', P, c.c_char_p, Z, Z)
begin = bind('begin', Z, P, P, P, Z)
publish = bind('publish', c.c_int, P, Z)
finish = bind('finish', c.c_int, P)
free = bind('free', None, P)
assert __debug__

adaptive = lib.veribiota_adaptive_new
adaptive.argtypes = [c.c_char_p,Z,c.POINTER(P),c.POINTER(P)]
verify = lib.veribiota_spatial_verify
verify.argtypes = [P,P,P,Z]
release = lib.veribiota_spatial_free
release.argtypes,release.restype = [P],None

for shape,tag,block in [([5,5,17],1,0),([8,8,65],2,7),([32]*3,3,4)]:
    n = shape[0]*shape[1]*shape[2]
    model = dict(version=1,shape=shape,spacing=[1]*3,endpoint=True,
                 labels=[1]*n,volumes={'v':1},interfaces={},parameters={},
                 reactions=[],species=[dict(name='a',domain='v',initial=0,diffusion=1)],
                 times=[i/256 for i in range(33)],max_step=.005)
    sync,worker = P(),P()
    def create(**extra):
        data=json.dumps(dict(model,**extra)).encode()
        return adaptive(data,len(data),c.byref(sync),c.byref(worker))
    for extra in (dict(cache_reference=True),dict(workers=2),dict(tile_planes=1)):
        assert create(**extra)==0 and not sync and not worker
    assert create()==tag and bool(sync)==(tag==1) and bool(worker)==(tag!=1)
    field=(c.c_double*(n*33))()
    ptr,size=P(c.addressof(field)),Z(len(field))
    def run():
        if sync:
            return verify(sync,c.byref(ptr),c.byref(size),1)
        assert begin(worker,c.byref(ptr),c.byref(size),1)==block
        for i in range(0,33,block):
            assert publish(worker,min(i+block,33))==0
        return finish(worker)
    try:
        assert run()==0
        for i in [0,n-1,16*n,len(field)-1]:
            field[i]=1e-6
            assert run()==2
            field[i]=0.
            assert run()==0
    finally:
        release(sync)
        free(worker)
    print('adaptive passed',n,tag,block)
