import numpy as np
from veribiota_adapter import init_checks,eval_batch,batch_status
import json,tempfile
from pathlib import Path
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
print('adapter passed')
