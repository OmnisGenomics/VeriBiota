"""Exercise either the standalone importer or the combined CLI."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

def exercise(root):
    src=root/"input.json"
    dst=root/"out"
    model=dict(id="exchange",species=["A","B"],parameters={"k":3},
               reactions=[{"name":"transfer","in":{"A":1},"out":{"B":1},
                           "rate":{"kind":"mass_action","k":"k"}}])
    def run(*args,ok=True,env=None):
        src.write_text(json.dumps(dict(schema="veribiota.model.v1",
            meta=dict(createdBy="008",createdAt="2026-12-24T00:00:00Z",
                      toolchain=dict(lean="4",mathlib="none")),model=model)))
        p=subprocess.run(sys.argv[1:]+["--in",str(src),"--out",str(dst),*args],
                         env=env,text=True,capture_output=True,timeout=60)
        assert (p.returncode==0 if ok else p.returncode>0), (args,p)
        if not ok:
            return
        file=model["id"]+".json"
        data=(dst/"models"/file).read_bytes()
        doc=json.loads(data)
        receipt=json.loads((dst/"imports"/file).read_bytes())
        assert doc["model"]["id"]==model["id"] and doc["model"]["species"]==model["species"]
        assert receipt["modelId"]==model["id"] and receipt["modelHash"]==doc["hash"]
        assert receipt["certified"] is False and receipt["theoremIds"]==[]
        assert receipt["modelFileDigest"]=="sha256:"+hashlib.sha256(data).hexdigest()
        assert not (dst/"certificates").exists() and not (dst/"checks").exists()
    run(ok=False)
    run("--emit-checks",ok=False)
    run("--emit-all","--sig-mode","signed-enforced",ok=False)
    run("--emit-all",env=dict(os.environ,VERIBIOTA_SIG_MODE="signed-soft"),ok=False)
    model["id"]="../escape"
    run("--emit-model",ok=False)
    model["id"]="exchange"
    model["species"]=["A","A","B"]
    run("--emit-model",ok=False)
    model["species"]=["A"]
    run("--emit-model",ok=False)
    assert not dst.exists()
    model["species"]=["A","B"]
    run("--emit-model")
    run("--emit-all","--compact")
    model["id"]="sir-demo"
    run("--emit-model")
    saved=(dst/"models/sir-demo.json").read_bytes()
    model["parameters"]["k"]=17
    for kind in ("checks","certificates"):
        old=dst/kind/"sir-demo.json"
        old.parent.mkdir()
        old.write_text("old")
        run("--emit-all",ok=False)
        assert old.read_text()=="old" and (dst/"models/sir-demo.json").read_bytes()==saved
        old.unlink()
    print("TESTED 12 import cases",sys.argv[1:])

with tempfile.TemporaryDirectory() as d:
    exercise(Path(d))
