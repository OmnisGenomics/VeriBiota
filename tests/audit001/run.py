"""VERIBIOTA-001. Run from the repo root on a clean build with target/debug/biosim-eval.
Use 'rust' or 'both' (also needs .lake/build/bin/veribiota). No implementation edits.
Numeric = violations of declared checks. Input = proposed strict admission rules:
nonempty stream, matching model and supplied digest, exact channel, width, integral counts,
fully resolved numeric weights. Valid = independent controls. Rust is a summary engine,
so its clean verdict on metadata outside its scope is not necessarily a Rust defect.
"""
import collections
import json
from pathlib import Path
import subprocess
import sys
import tempfile

cases = json.loads(r'''[
{"type":"numeric","name":"negative-count-0","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[-1,1,1]}]},
{"type":"numeric","name":"negative-conc-0","checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0.01}],"species":["S","I","R"],"rows":[{"conc":[-1,1,1]}]},
{"type":"numeric","name":"negative-count-1","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[1,-1,1]}]},
{"type":"numeric","name":"negative-conc-1","checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0.01}],"species":["S","I","R"],"rows":[{"conc":[1,-1,1]}]},
{"type":"numeric","name":"negative-count-2","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[1,1,-1]}]},
{"type":"numeric","name":"negative-conc-2","checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0.01}],"species":["S","I","R"],"rows":[{"conc":[1,1,-1]}]},
{"type":"numeric","name":"late-negative","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[2,2,0]},{"counts":[1,-1,0]}]},
{"type":"numeric","name":"negative-count-with-conc","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[-1,2,0],"conc":[1,1,1]}]},
{"type":"numeric","name":"balance-up","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[3,2,0]}]},
{"type":"numeric","name":"balance-down","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[1,2,0]}]},
{"type":"numeric","name":"late-drift","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[2,2,0]},{"counts":[3,2,0]}]},
{"type":"numeric","name":"relative-zero","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"relative","value":0.1}}],"species":["S","I","R"],"rows":[{"counts":[3,2,0]}]},
{"type":"numeric","name":"relative-nonzero","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"relative","value":0.1},"baseline":10}],"species":["S","I","R"],"rows":[{"counts":[12,0,0]}]},
{"type":"numeric","name":"named-balance","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"X":1,"Y":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["X","Y","Z"],"rows":[{"counts":[3,2,0]}]},
{"type":"input","name":"absent","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{}]},
{"type":"input","name":"empty","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[]}]},
{"type":"input","name":"short","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[1]}]},
{"type":"input","name":"extra","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[1,1,1,1]}]},
{"type":"input","name":"fractional","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[0.5,1,1]}]},
{"type":"input","name":"wrong-channel","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"conc":[1,1,1]}]},
{"type":"input","name":"bad-number","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":["x",1,1]}]},
{"type":"input","name":"wrong-model","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[2,2,0],"modelHash":"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}]},
{"type":"input","name":"wrong-digest","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[2,2,0],"checksDigest":"sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}]},
{"type":"input","name":"empty-stream","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[]},
{"type":"input","name":"missing-weighted-state","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[0]}]},
{"type":"input","name":"unmapped-weight","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"X":1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[3,2,0]}]},
{"type":"input","name":"invalid-weight","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":"bad"},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[3,2,0]}]},
{"type":"input","name":"missing-map","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"X":1,"Y":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":null,"rows":[{"counts":[3,2,0]}]},
{"type":"valid","name":"nonnegative","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[2,2,0]}]},
{"type":"valid","name":"zero","checks":[{"type":"positivity_counts","species":["S","I","R"]}],"species":["S","I","R"],"rows":[{"counts":[0,0,0]}]},
{"type":"valid","name":"balanced","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[2,2,0]}]},
{"type":"valid","name":"relative-zero-equal","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"relative","value":0.1}}],"species":["S","I","R"],"rows":[{"counts":[2,2,0]}]},
{"type":"valid","name":"tolerated-conc","checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0.01}],"species":["S","I","R"],"rows":[{"conc":[-0.005,1,1]}]},
{"type":"valid","name":"tolerance-boundary","checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0.01}],"species":["S","I","R"],"rows":[{"conc":[-0.01,1,1]}]},
{"type":"valid","name":"positive-conc","checks":[{"type":"positivity_conc","species":["S","I","R"],"tolerance":0.01}],"species":["S","I","R"],"rows":[{"conc":[1,1,1]}]},
{"type":"valid","name":"baseline-ten","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0},"baseline":10}],"species":["S","I","R"],"rows":[{"counts":[12,2,0]}]},
{"type":"valid","name":"multiple","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"S":1,"I":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["S","I","R"],"rows":[{"counts":[2,2,0]},{"counts":[3,3,0]}]},
{"type":"valid","name":"named","checks":[{"type":"lin_invariant","name":"balance","proofId":"audit.balance","weights":{"X":1,"Y":-1},"strict":true,"tolerance":{"mode":"absolute","value":0}}],"species":["X","Y","Z"],"rows":[{"counts":[2,2,0]}]}
]''')
assert len(cases) == len({c["name"] for c in cases}) == 38
mode = sys.argv[1]
assert mode in ("rust", "both")
assert not Path("target/release/biosim-eval").exists(), "stale release evaluator"
model = "sha256:" + "a"*64
totals = collections.Counter()
with tempfile.TemporaryDirectory() as tmp:
    checks, results = Path(tmp)/"checks.json", Path(tmp)/"results.jsonl"
    for c in cases:
        bundle = dict(schema="veribiota.checks.v1", modelHash=model,
                      generatedAt="2026-12-24T00:00:00Z", checks=c["checks"],
                      canonicalization=dict(scheme="veribiota-canon-v1", newlineTerminated=True),
                      toolchain=dict(lean="4.9.0", mathlib="v4.9.0"))
        if c["species"] is not None:
            bundle["species"] = c["species"]
        checks.write_text(json.dumps(bundle)+"\n")
        results.write_text("".join(json.dumps({"modelHash": model, "t": i, **row})+"\n"
                                   for i,row in enumerate(c["rows"])))
        def run(*cmd):
            p = subprocess.run(cmd, capture_output=True, text=True, timeout=20)
            if p.returncode < 0 or "panicked" in p.stderr or "biosim-eval not found" in p.stderr:
                raise RuntimeError(p)
            return p
        r = run("target/debug/biosim-eval","--checks",checks,"--results",results,"--json")
        verdict = "error" if r.returncode else ("flag" if json.loads(r.stdout)["violated"] else "clean")
        totals["rust",c["type"],verdict] += 1
        print(c["type"],c["name"],verdict,r.returncode,r.stdout.strip(),r.stderr.strip()[:180])
        if mode == "both":
            p = run(".lake/build/bin/veribiota","verify","results",checks,results)
            if not p.returncode:
                assert "verify-results: validated" in p.stdout, p
            status = "reject" if p.returncode else "accept"
            totals["cli",c["type"],status] += 1
            print("CLI",c["name"],status,p.returncode,p.stdout.strip(),p.stderr.strip()[:240])
for k,v in sorted(totals.items()):
    print("TOTAL",*k,v)
assert totals["rust","valid","clean"] >= 1
if mode=="both":
    assert totals["cli","valid","accept"] >= 1
