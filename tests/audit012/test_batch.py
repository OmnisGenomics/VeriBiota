import numpy as np

import json,tempfile
from pathlib import Path
def main():
    from veribiota_adapter import init_checks,eval_batch,batch_status
    with tempfile.TemporaryDirectory() as d:
        p=Path(d)/'test.json'
        p.write_text(json.dumps(dict(modelHash='test',species=['X','Y'],checks=[dict(type='expression',formula='sqrt(X) > Y')])))
        init_checks(p)
        a=np.array([[4,1],[-1,0],[4,2],[5e-324,0],[np.nan,0]])
        assert batch_status(a).tolist()==[0,1,2,3,1]
        eval_batch(a[:1])
        eval_batch(np.array([[4,1]],dtype=np.int64))
        for x in (a,a[::2],a.astype(np.float32),a[:0],np.zeros((1,1)),a.astype('>f8')):
            try: eval_batch(x)
            except (ValueError,TypeError,RuntimeError): pass
            else: raise AssertionError(x)
        names = [f"{v}{i}" for v in "AB" for i in range(1000)]
        checks = [dict(type="expression",formula=f"A{i} <= B{i}") for i in range(1000)]
        p.write_text(json.dumps(dict(modelHash="test",species=names,checks=checks)))
        init_checks(p)
        rng=np.random.default_rng(120012)
        # Every lane is independently decisive once. Include subnormals,
        # extreme exponents, signed zeros and finite equality.
        raw=rng.bit_generator.random_raw((1000,1000)).view(np.float64)
        raw[~np.isfinite(raw)] = 0.
        raw[:,0] = -0.
        a=np.concatenate([raw,raw],axis=1)
        eval_batch(a)
        idx=np.arange(1000)
        a[idx,idx]=np.nextafter(raw[idx,idx],np.inf)
        assert (batch_status(a)==2).all()
    print("Batch statuses and 1000 independently decisive lanes passed")

if __name__ == "__main__":
    assert __debug__
    main()
