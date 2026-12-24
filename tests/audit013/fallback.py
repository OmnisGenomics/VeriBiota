"""100,000 comparisons per timed call. Supply the 012 and 013 shared libraries."""
import ctypes as C
import sys,json,time,statistics
import numpy as np

assert __debug__
libs=[C.CDLL(p) for p in sys.argv[1:]]
assert len(libs)==2
names=[f"V{i}" for i in range(2000)]
doc=json.dumps(dict(modelHash="test",species=names,checks=[
    dict(type="expression",formula=f"(V{i}-V{i+1000})^2 <= 10000") for i in range(1000)
])).encode()
for lib in libs:
    assert lib.veribiota_checks_init(None,doc,0)==0
    lib.veribiota_checks_batch.argtypes=[C.c_void_p,C.c_size_t,C.c_size_t,C.c_int,C.c_void_p]

# Binary64 100 - 2^-50 rounds to 100. The exact difference is strictly smaller.
rng=np.random.default_rng(130130)
order=rng.permutation(100000)
state=np.zeros((100,2000),dtype=np.float64)
state[:,1000:]=2.**-50
status=np.zeros(100,dtype=np.uint8)
args=state.ctypes.data,100,2000,0,status.ctypes.data
for n in [0,100,1000,10000,50000,100000]:
    state[:,:1000]=99
    state[np.unravel_index(order[:n],(100,1000))]=100
    samples=[[],[]]
    for trial in range(32):
        for j in range(2):
            i=(trial+j)%2
            start=time.perf_counter_ns()
            assert libs[i].veribiota_checks_batch(*args)==0 and not status.any()
            duration=time.perf_counter_ns()-start
            if trial: samples[i].append(duration/1e6)
    print(json.dumps(dict(fallbacks=n,median_ms=list(map(statistics.median,samples)),samples_ms=samples)),flush=True)
