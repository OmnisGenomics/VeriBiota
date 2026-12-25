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

for width in (17,65,111):
    shape = [4, 4 if width!=111 else 20, width]
    n = shape[0]*shape[1]*width
    frames = 17
    model = dict(version=1, shape=shape, spacing=[1]*3, endpoint=True,
                 labels=[1]*n,volumes={'v':1},interfaces={},parameters={},
                 reactions=[],species=[dict(name='x',domain='v',initial=1,diffusion=0.5)],
                 times=[i/32 for i in range(frames)], max_step=1/32)
    raw = json.dumps(model).encode()
    block = {17:12,65:8,111:4}[width]
    field = (c.c_double*(frames*n))(*([1.]*(frames*n)))
    ptr, size = P(c.addressof(field)), Z(len(field))
    w = new(raw,len(raw),0)
    assert w
    def start():
        return begin(w,c.byref(ptr),c.byref(size),1)
    def run():
        assert start()==block
        for i in range(0,frames,block):
            assert publish(w,min(i+block,frames))==0
        return finish(w)
    try:
        assert finish(w)==1 and publish(w,block)==1
        size.value-=1
        assert start()==0
        size.value+=1
        assert run()==0
        assert start()==block and finish(w)==1
        assert start()==block and start()==0 and finish(w)==1
        assert start()==block and publish(w,block+1)==1 and finish(w)==1
        assert start()==block and publish(w,block)==0 and publish(w,block)==1 and finish(w)==1
        for i in (0,n*block-1,n*block,len(field)-1):
            for x in (1.000001,float('nan'),-1.):
                field[i]=x
                assert run()==2
                field[i]=1.
                assert run()==0
        assert start()==block and publish(w,block)==0
    finally:
        free(w)
    print('worker passed',n,'sites, batch',block)
