"""Fixed-seed exact reference. Values are integers or binary fractions."""
from fractions import Fraction as F
from collections import Counter, defaultdict
import random, json, sys

groups = "counts conc absolute relative zero signed mixed_first mixed_last cancellation product".split()
def generate():
    rng = random.Random(300032027)
    for group in groups:
        seen = set()
        while len(seen) < 10000:
            i = len(seen)
            channel = 'counts'
            names = list('ABC')
            rng.shuffle(names)
            a,b,c = names
            state = {x:rng.randrange(1,100000) for x in names}
            checks = []
            def linear(w, base, tol=0, mode="absolute"):
                checks.append(dict(type="lin_invariant", strict=True, proofId="audit",
                    name="balance", weights=w, baseline=base, tolerance=dict(mode=mode,value=tol)))
            if group == "counts":
                state[a] *= (-1)**i
                state[c] *= -1
                checks.append(dict(type="positivity_counts",species=[a,b]))
            elif group == "conc":
                channel = "conc"
                tol = rng.randint(1,200)/256
                state[a] = -tol + rng.choice([-1,0,1])/1024
                state[c] *= -1
                checks.append(dict(type="positivity_conc",species=[a,b],tolerance=tol))
            elif group in ("absolute","relative","zero","signed"):
                k = rng.choice([-3,-2,2,3])
                base = 0 if group=="zero" else rng.randint(1,1000)*16
                if group=="signed": base *= -1
                relative = group != "absolute"
                tol = rng.randint(0,4)/16 if relative else rng.randint(0,30)
                radius = int(abs(base)*tol if relative else tol)
                delta = rng.choice([0,radius,radius+1,-radius-1])
                state[a] = base + delta - k*state[b]
                linear({a:1,b:k},base,tol,"relative" if relative else "absolute")
            elif group.startswith("mixed"):
                # Exactly one decisive failure, or both pass. Alternate its position.
                state[a] *= -1 if i%3==1 else 1
                state[b] = state[c] + int(i%3==2)
                checks.append(dict(type="positivity_counts",species=[a]))
                linear({b:1,c:-1},0)
                if group=="mixed_last": checks.reverse()
            elif group=="cancellation":
                large = 2**53
                state.update(A=large,B=rng.randint(0,999999),C=large)
                linear(dict(A=1,B=1,C=-1),state['B']+rng.choice([0,1,-1]))
            else:
                # Exact residual after subtracting two large integer products.
                x = rng.randrange(2**51,2**52)
                k = rng.randint(5,64)
                state.update(A=x+1,B=x)
                linear(dict(A=k,B=-k),rng.choice([k,k+1,k-1]))
            key = (tuple(names), tuple(state.values()), json.dumps(checks,sort_keys=True))
            if key in seen:
                continue
            seen.add(key)
            yield dict(schema="veribiota.checks.v1",generatedAt="2026-12-24T00:00:00Z",
                modelHash="sha256:"+"a"*64,toolchain=dict(lean="4.9.0",mathlib="v4.9.0"),
                canonicalization=dict(scheme="veribiota-canon-v1",newlineTerminated=True),
                checks=checks,species=names,state=[state[n] for n in names],channel=channel,group=group)

def failed(j):
    x = dict(zip(j["species"],map(F,j["state"])))
    for check in j["checks"]:
        if check["type"].startswith("positivity"):
            yield min(x[n] for n in check["species"]) < -F(check.get("tolerance",0))
        else:
            value = sum(x[n]*w for n,w in check["weights"].items())
            base = F(check["baseline"])
            tol = check["tolerance"]
            bound = F(tol["value"])*(abs(base) if tol["mode"]=="relative" else 1)
            yield abs(value-base)>bound

if sys.argv[1]=="generate":
    for j in generate(): print(json.dumps(j,separators=(',',':')))
else:
    counts = defaultdict(Counter)
    examples = set()
    for i,(line,l,r) in enumerate(zip(open("cases"),open("lean.out"),open("rust.out"),strict=True)):
        j = json.loads(line)
        p,q,n = l.split()
        a,b = r.split()
        assert all(x in ("true","false") for x in (a,b,p,q))
        assert int(n)==len(j["checks"])
        truth = any(list(failed(j)))
        for g in (j["group"],"total"):
            t=counts[g]
            t["cases"]+=1
            t["bad"]+=truth
            t["disagree_default"]+=a!=p
            t["disagree_loaded"]+=a!=q
            t["rust_diff"]+=a!=b
            for name,v in zip(("rust","plain","loaded"),(a,p,q)):
                t[name+("_FA" if truth else "_FR")]+= (v=="true")!=truth
        key=(j["group"],truth)
        if key not in examples and (a!=q or (a=="true")!=truth or p!=q):
            print("EXAMPLE",i,truth,a,p,q,line.strip())
            examples.add(key)
    assert counts["total"]["cases"]==100000
    for group,t in counts.items(): print("RESULT",group,json.dumps(t))
