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

def advance(state, width):
    out = []
    for i, value in enumerate(state):
        change = -0.25 * value
        for stride, size in ((1, width), (width, 3), (3*width, 2)):
            j = (i // stride) % size
            for sign in (-1, 1):
                neighbor = i + stride * (sign if 0 <= j+sign < size else -sign)
                change += 0.5 * (state[neighbor] - value)
        out.append(value + change / 32)
    return out


callback = c.CFUNCTYPE(c.c_int,Z,c.POINTER(P),Z,Z)
stream = lib.veribiota_spatial_stream_blocks
stream.argtypes,stream.restype = [P,Z,callback],c.c_int

def check(width, mode):
    rng = random.Random(18000 + width)
    state = [rng.random() + 0.25 for _ in range(6*width)]
    model = dict(version=1, backend=mode, shape=[2, 3, width], spacing=[1]*3,
                 labels=[1]*len(state), volumes={'v':1}, interfaces={}, endpoint=True,
                 species=[dict(name='x', domain='v', diffusion=0.5, initial=state)],
                 parameters={'k':0.25}, times=[i/32 for i in range(6)], max_step=1/32,
                 reactions=[dict(domain='v', formula='x*k', changes={'x':-1}, reversible=False)])
    raw = json.dumps(model).encode()
    plan = new(raw, len(raw))
    if not plan:
        return False
    try:
        history = state.copy()
        for _ in range(5):
            end = advance(advance(state, width), width)
            state = [(x+y)/2 for x,y in zip(state, end)]
            history.extend(state)
        field = (c.c_double*len(history))(*history)
        ptr, n = P(c.addressof(field)), Z(len(history))
        assert verify(plan,c.byref(ptr),c.byref(n),1) == 0
        @callback
        def get(first,fields,count,num):
            if count != 1 or first*6*width+num > len(history):
                return 1
            fields[0]=ptr.value+first*6*width*8
            return 0
        for block in (1,4,8):
            assert stream(plan,block,get)==0
            for i in (0,6*width-1,24*width,len(history)-1):
                field[i]+=1e-6
                assert stream(plan,block,get)==2
                field[i]=history[i]
        assert stream(plan,0,get)==1
        assert stream(plan,1,callback(lambda *_:1))==1
        return True
    finally:
        free(plan)


for backend in ('portable','auto','avx2','avx512'):
    widths = (4,5,8,9,16,17,32,33,65)
    results = [check(w,backend) for w in widths]
    if not any(results) and backend in ('avx2','avx512'):
        print(backend, 'unavailable')
        continue
    assert all(results), (backend,results)
    print('stream checks', backend, '27 clean, 108 mutations, 18 invalid or aborted')
