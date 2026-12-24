"""Independent Fraction truth for 100,000 new nonlinear predicates."""
from fractions import Fraction as F
import json
from pathlib import Path
import random
import subprocess
import sys

rng = random.Random(90009009)
header = dict(schema="veribiota.checks.v1", generatedAt="2026-12-24T00:00:00Z",
              toolchain=dict(lean="4.9.0", mathlib="v4.9.0"), modelHash="sha256:"+"a"*64,
              canonicalization=dict(scheme="veribiota-canon-v1", newlineTerminated=True),
              species=["A","B","C"])

def bundle(formula):
    return dict(header, checks=[dict(type="expression", formula=formula)])

def generate():
    for i in range(100000):
        state = [rng.uniform(-1e6,1e6), rng.uniform(0.01,100), rng.uniform(-10,10)]
        if i % 500 == 0:
            state[0] = 5e-324
        if i % 500 == 1:
            state[0] = sys.float_info.max
        a,b,c = map(F,state)
        match i % 5:
            case 0: formula,v = "A*B/(B+abs(C))", a*b/(b+abs(c))
            case 1: formula,v = "A^2/(B^2+A^2)", a*a/(b*b+a*a)
            case 2: formula,v = "max(-A^2,min(C,B))", max(-a*a,min(c,b))
            case 3: formula,v = "(A-C)^3/B+0.125", (a-c)**3/b+F(1,8)
            case 4: formula,v = "abs(A/B-C)*B", abs(a/b-c)*b
        # Choose the representable threshold nearest the computed value.
        bound = float(v)
        k = F(bound)
        op,ok = [("<",v<k),(">",v>k),("<=",v<=k),(">=",v>=k),("==",v==k),("!=",v!=k)][i%6]
        # Bind threshold as a fourth binary64 input, including subnormal values.
        j = bundle(f"{formula} {op} K")
        j.update(species=["A","B","C","K"], state=state+[bound],channel="conc")
        yield json.dumps(j,separators=(",",":")), not ok

truth = []
with open("nonlinear.jsonl","w") as stream:
    for line,bad in generate():
        print(line,file=stream)
        truth.append(bad)
with open("nonlinear.jsonl","rb") as stream:
    out = subprocess.check_output([sys.argv[1]],stdin=stream).decode().splitlines()
assert len(out) == len(truth) == 100000
for i,(row,bad) in enumerate(zip(out,truth)):
    assert row.split() == [str(bad).lower()]*2, (i,row,bad)
print("NONLINEAR",len(out),"invalid",sum(truth),"errors",0)

def cli(formula, expected, **changes):
    check = bundle(formula)
    check.update(changes)
    Path("input.json").write_text(json.dumps(check))
    Path("rows.jsonl").write_text("".join(json.dumps(dict(modelHash=header["modelHash"],conc=row))+"\n"
                                         for row in [[3,4,5],[0,1,1]]))
    result = subprocess.run([sys.argv[2],"verify","results","input.json","rows.jsonl"],capture_output=True)
    assert (result.returncode == 0) == expected, (formula,result)

for source in ["A^2+B^2 == C^2","0.1+0.2 == 0.3","min(A,B) <= max(A,B)",
               "-2^2 == -4", "1/3*3 == 1", "A/B >= 0", "2*3+1 == 7"]:
    cli(source,True)
for source in ["A > 0","A^2+B^2 != C^2","1/A > 0","A^0 == 1","Z == 1",
               "unknown(A) > 0","A == A == A","1 == 1 junk","A^33 > 0","1/0 == 0",
               "A == ", "A == B; exit", "("*40+"A"+")"*40+" == A", "A"*4100+" == 0",
               "(((B^32)^32)^32)^32 > 0", "min(A) == 0","1. == 1","A^2^3 == 0"]:
    cli(source,False)
cli("A == A",False,species=[])
cli("A == A",False,species=["A","A","C"])
cli("A == A",False,checks=[dict(type="expression",formula="A == A",strict=False)])
print("CLI 7 positive and 21 negative controls passed")
