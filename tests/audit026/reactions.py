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


from array import array
from statistics import median
from time import perf_counter_ns as now
import math

class Field(c.Structure):
    _fields_=[('data',P),('len',Z)]
arrays=lib.veribiota_adaptive_arrays_new
arrays.argtypes=[c.c_char_p,Z,P,Z,P,Z,c.POINTER(P),c.POINTER(P)]

def exercise(shape,k):
    n=math.prod(shape)
    labels=array('B',[1])*n
    values=[array('d',[0.25+j])*n for j in range(k)]
    sync,worker=P(),P()
    model=dict(version=1,shape=shape,spacing=[1]*3,endpoint=True,
               volumes={'v':1},interfaces={},parameters={'f':5,'r':1},reactions=[
                   dict(domain='v',formula='f*a0',changes={'a0':-1,'a1':1},reversible=False),
                   dict(domain='v',formula='a1*r',changes={'a0':1,'a1':-1},reversible=False)],
               times=[i/256 for i in range(33)],max_step=.005)
    def metadata(binary):
        species=[dict(name='a'+str(j),domain='v',initial=[] if binary else v.tolist(),
                      diffusion=1) for j,v in enumerate(values)]
        return json.dumps(dict(model,labels=[] if binary else labels.tolist(),species=species)).encode()
    def buffers():
        return (Field*k)(*(Field(*v.buffer_info()) for v in values))
    def create(binary):
        data=metadata(binary)
        out=c.byref(sync),c.byref(worker)
        if binary:
            return arrays(data,len(data),*labels.buffer_info(),buffers(),k,*out)
        return adaptive(data,len(data),*out)
    def close():
        if sync: release(sync)
        if worker: free(worker)
    data=metadata(True)
    def reject(b=None,count=k,sites=n,raw=data):
        assert arrays(raw,len(raw),labels.buffer_info()[0],sites,b,count,c.byref(sync),c.byref(worker))==0
        assert not sync and not worker
    reject()
    reject(buffers(),count=0)
    reject(buffers(),sites=n-1)
    reject(buffers(),raw=data[:-1])
    reject(buffers(),raw=metadata(False))
    for ptr,length in [(None,n),(1,n),(values[0].buffer_info()[0],n-1),(1,2**30)]:
        b=buffers()
        b[0]=Field(ptr,length)
        reject(b)
    values[0][0]=float('nan')
    reject(buffers())
    values[0][0]=.25
    hist=[v*33 for v in values]
    ptr=(P*k)(*(v.buffer_info()[0] for v in hist))
    size=(Z*k)(*[len(v) for v in hist])
    def run():
        if sync:return verify(sync,ptr,size,k)
        block=begin(worker,ptr,size,k)
        assert block
        for i in range(0,33,block):
            assert publish(worker,min(i+block,33))==0
        return finish(worker)
    tags=set()
    for binary in [False,True]:
        tag=create(binary)
        assert tag in (1,2,3)
        tags.add(tag)
        labels[0]=0
        values[0][0]=9
        try:
            assert run()==0
            for v in hist:
                for i in (0,16*n,-1):
                    old=v[i]
                    v[i]=old+0.1
                    assert run()==2
                    v[i]=old
                    assert run()==0
        finally:
            close()
            labels[0]=1
            values[0][0]=.25
    assert len(tags)==1
    timings=[[],[]]
    for j in range(10):
        for binary in [j%2,1-j%2]:
            t=now()
            tag=create(binary)
            timings[binary].append((now()-t)/1e6)
            assert tag in tags
            close()
    a,b=map(median,timings)
    print('VB026',n,k,tag,round(a,4),round(b,4),round(100*(1-b/a),2),flush=True)

for shape in [[5,5,17],[8,8,65],[32]*3,[32,55,111]]:
    for k in [3]:
        exercise(shape,k)
