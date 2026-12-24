"""python scaling.py old-library new-library. No solver or NumPy required."""
import ctypes as c
import json
from statistics import median, quantiles
import sys
from time import perf_counter_ns

class Row(c.Structure):
    _fields_ = [("t", c.c_double), ("counts", c.c_void_p), ("n", c.c_size_t),
                ("conc", c.c_void_p), ("width", c.c_size_t)]

class Outcome(c.Structure):
    _fields_ = [("t", c.c_double), ("neg", c.c_bool), ("bad", c.c_bool),
                ("absolute", c.c_double), ("relative", c.c_double)]

old,new = map(c.CDLL,sys.argv[1:])
batch = new.veribiota_checks_batch
batch.argtypes = [c.c_void_p,c.c_size_t,c.c_size_t,c.c_int,c.c_void_p]

def measure(group,n):
    if group == "limits":
        names = ["X","Y"]
        fs = [f"abs(X-Y)/abs(Y) <= {i}/10000" for i in range(n,0,-1)]
        data = [[1+j/2000000,1] for j in range(100)]
    elif group == "shared":
        names = ["X","Y","Z","K"]
        fs = [f"abs(X-Y)/abs(Y)+{i}*Z <= K" for i in range(1,n+1)]
        data = [[1+j/1000,1,0.0001,1] for j in range(100)]
    else:
        names = [f"{v}{i}" for v in "AB" for i in range(n)]
        fs = [f"A{i} <= B{i}" for i in range(n)]
        data = [[(j+i)/2000 for i in range(n)] + [1.]*n for j in range(100)]
    width = len(names)
    buf = (c.c_double*(width*100))(*(x for row in data for x in row))
    status = (c.c_uint8*100)()
    doc = json.dumps(dict(modelHash="test",species=names,
                          checks=[dict(type="expression",formula=f) for f in fs])).encode()
    for lib in (old,new):
        assert lib.veribiota_checks_init(None,doc,0) == 0
    rows = [Row(j,None,0,c.addressof(buf)+8*j*width,width) for j in range(100)]
    result = Outcome()
    def scalar(lib):
        for row in rows:
            assert lib.veribiota_checks_eval(c.byref(row),c.byref(result))==0 and not result.bad
    def matrix():
        assert batch(buf,100,width,0,status)==0 and not any(status)
    runs = [lambda:scalar(old),lambda:scalar(new),matrix]
    for run in runs:
        run()
    timings = [[],[],[]]
    for trial in range(21):
        for j in range(3):
            k=(j+trial)%3
            start=perf_counter_ns()
            runs[k]()
            timings[k].append((perf_counter_ns()-start)/1000)
    # Corrupt the last input of alternating rows and require exact agreement.
    for j in range(0,100,2):
        buf[(j+1)*width-1] = -1
    assert batch(buf,100,width,0,status)==0
    for j,row in enumerate(rows):
        for lib in (old,new):
            assert lib.veribiota_checks_eval(c.byref(row),c.byref(result))==status[j]==(2 if j%2==0 else 0)
    return dict(group=group,n=n,median_us=[median(t) for t in timings],
                p95_us=[quantiles(t,n=20,method="inclusive")[18] for t in timings],
                samples_us=timings)

assert __debug__
for group in ["limits","shared","independent"]:
    for n in [1,10,100,1000]:
        print(json.dumps(measure(group,n)),flush=True)
