"""Generate nested predicates independently of the runtime grammar implementation.
Run with python tests/audit009/composition.py /path/to/biosim-eval
"""
import json
from fractions import Fraction as F
from pathlib import Path
import random
import subprocess
import sys
from tempfile import TemporaryDirectory

rng = random.Random(90010001)
names = list("ABC")
state = [1.1, -0.125, 7.25]
atoms = list(zip(names, map(F, state))) + [(s, F(s)) for s in ("2", "3", "0.2", "0.01")]

def make(depth):
    if depth == 0 or rng.random() < 0.2:
        return rng.choice(atoms)
    a,x = make(depth-1)
    op = rng.choice(["+", "-", "*", "/", "abs", "neg", "^", "min", "max"])
    if op == "neg":
        return f"(-{a})",-x
    if op == "abs":
        return f"abs({a})",abs(x)
    if op == "^":
        return f"({a})^2",x*x
    b,y = make(depth-1)
    if op in ("min","max"):
        return f"{op}({a},{b})",(min if op=="min" else max)(x,y)
    return f"({a}{op}{b})",{"+":lambda:x+y,"-":lambda:x-y,"*":lambda:x*y,"/":lambda:x/y}[op]()

exe = Path(sys.argv[1]).resolve()
with TemporaryDirectory() as d:
    root = Path(d)
    row = root/"row.jsonl"
    row.write_text(json.dumps(dict(modelHash="composition",conc=state))+"\n")
    checks = root/"checks.json"
    tested = 0
    while tested < 5000:
        try:
            a,x = make(5)
            b,y = make(4)
        except ZeroDivisionError:
            continue
        op,valid = rng.choice([("<",x<y),(">",x>y),(">=",x>=y),("<=",x<=y),("==",x==y),("!=",x!=y)])
        formula = f"{a} {op} {b}"
        checks.write_text(json.dumps(dict(modelHash="composition",species=names,
                                          checks=[dict(type="expression",formula=formula)])))
        raw = subprocess.check_output([exe,"--checks",checks,"--results",row,"--json"])
        assert json.loads(raw)["violated"] == (not valid), (formula,x,y,raw)
        tested += 1
    print("COMPOSED",tested,"errors",0)
