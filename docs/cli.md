# VeriBiota CLI & Adapter

This repository ships two entrypoints:

- `./veribiota` — source launcher. It routes imports and runtime commands to independent tools. Profile checks and `VERIBIOTA_ARGS_JSON` use the combined CLI.
- `veribiota` — the Python EditDAG adapter CLI (installed via `python -m pip install .`).

If you install the Python package, use `./veribiota` for the Lean CLI examples below to avoid name conflicts.

For stable exit codes and how failures surface in CI, see [`docs/FAILURE_MODES.md`](FAILURE_MODES.md).

## Install & Build (Lean CLI)
```bash
elan toolchain install $(cat lean-toolchain)
lake -f runtime.lean build veribiota-import veribiota-runtime
./veribiota --help
```

The targets can be built individually. Both use the pinned Lean standard toolchain, without a Mathlib checkout. The alternate Lake manifest is isolated under .lake and may produce a deprecation warning on Lean 4.9. To build the proof library use `lake exe cache get` and `lake build Biosim`. Build the combined CLI with `lake build veribiota`.

For repeated execution call the binaries in `.lake/tools/bin` directly. Put the Rust evaluator beside the runtime. The importer takes `--in` directly. Use the combined CLI for profiles. The tools expect SHA-256 command line utilities on PATH. Signing also requires OpenSSL.

## Emit demo artifacts
```bash
./veribiota --emit-all --out build/artifacts
# Writes:
#   build/artifacts/models/sir-demo.json
#   build/artifacts/certificates/sir-demo.json (+ .sha256)
#   build/artifacts/checks/sir-demo.json (+ .sha256)
```

## Canonicalization Utilities
```bash
./veribiota --canon build/artifacts/checks/sir-demo.json \
  --out build/artifacts/checks/sir-demo.json
./veribiota --checks-schema
# prints: veribiota.checks.v1 / canonicalization: veribiota-canon-v1 (newlineTerminated)
./veribiota --version
# prints: veribiota <toolkit> (<Lean-version>)
./veribiota --schema-info
# prints canonical schema IDs + canonicalization scheme
```

## Signing Modes (dev → soft → enforced)
```bash
# dev (unsigned) — default:
./veribiota --emit-all --out build/artifacts

# signed-soft (CI/staging):
export VERIBIOTA_SIG_MODE=signed-soft
export VERIBIOTA_SIG_KID=veribiota-prod-2025-q1
export VERIBIOTA_SIG_KEY=~/veribiota-secrets/veribiota_ed25519.pem
./veribiota --emit-all --out build/artifacts

# signed-enforced (prod):
export VERIBIOTA_SIG_MODE=signed-enforced
export VERIBIOTA_SIG_KID=veribiota-prod-2025-q1
export VERIBIOTA_SIG_KEY=~/veribiota-secrets/veribiota_ed25519.pem
./veribiota --emit-all --out build/artifacts
```

## Import an external model

```bash
./veribiota import --in model.json --emit-model --out build/imported
.lake/tools/bin/veribiota-import --in model.json --emit-model --out build/second
```

The importer writes `models/<id>.json` and `imports/<id>.json` with SHA-256 sidecars. The receipt records the normalized model hash and exact output file digest. It reports structural validation only. No mathematical proof or runtime check is inferred from a rate tag. Use distinct, nonempty species names and a filename-safe identifier.

For imports, legacy `--emit-all` aliases `--emit-model`. Requests for checks or signed imports fail. Existing checks or certificates with the same ID block output. Use a fresh directory and treat earlier SIR evidence attached to arbitrary imports as invalid. The standalone demo emission command above remains available.

## Verify Certificates & Checks
```bash
# JWKS must contain public key w/ kid=veribiota-prod-2025-q1
./veribiota verify checks build/artifacts/checks/sir-demo.json \
  --jwks security/jwks.json --print-details
./veribiota verify cert   build/artifacts/certificates/sir-demo.json \
  --jwks security/jwks.json --print-details
```

If you emitted **unsigned** artifacts (default), verify in unsigned mode:

```bash
./veribiota verify checks build/artifacts/checks/sir-demo.json --sig-mode unsigned
./veribiota verify cert   build/artifacts/certificates/sir-demo.json --sig-mode unsigned
```

## Results Verification
Requires the Rust helper (`biosim-eval`). Build it once with:
```bash
cargo build --target-dir target --manifest-path engine/biosim-checks/Cargo.toml --bin biosim-eval --release
```

```bash
# newline-delimited snapshots (JSONL) -> drift/positivity checks
./veribiota verify results build/artifacts/checks/sir-demo.json results.jsonl

# Exit codes
#   0 = ok
#   1 = invalid results JSON / mismatch / biosim-eval missing or failed
#   2 = empty results file
#   3 = checks digest mismatch
#   4 = invalid checks JSON (schema/parse error)
```

The verifier requires `biosim-eval` beside the runtime or under `target/{release,debug}`. If you just
want the “build it if needed then run” path, use `make verify-results`. See
`docs/simulator-integration.md` for adapter options.

## Simulate (demo)
```bash
# Generate a small SIR trajectory (JSONL) and verify metadata
./veribiota simulate --steps 50 --dt 0.25 --out build/results/sir-sim.jsonl
./veribiota verify results build/artifacts/checks/sir-demo.json build/results/sir-sim.jsonl

# SSA-like trajectory (stubbed) instead of ODE stepping
./veribiota simulate --ssa --steps 50 --dt 0.25 --out build/results/sir-ssa.jsonl
./veribiota verify results build/artifacts/checks/sir-demo.json build/results/sir-ssa.jsonl

# Optional: evaluate drift/positivity with Rust helper (if built)
cargo build --target-dir target --manifest-path engine/biosim-checks/Cargo.toml --bin biosim-eval
./target/debug/biosim-eval --checks build/artifacts/checks/sir-demo.json --results build/results/sir-sim.jsonl
./target/debug/biosim-eval --json --checks build/artifacts/checks/sir-demo.json --results build/results/sir-sim.jsonl

# Makefile shortcuts
make simulate        # emit ODE trajectory + verify metadata
make eval            # build biosim-eval and print text + JSON summaries
make verify-results  # build biosim-eval if available, then run CLI verify
make check           # validate checks & certificate JSON against schemas
```

## Python adapter & JSON-only checks

The Python package `veribiota` provides a lightweight, Lean-free adapter for
structural checks and Lean suite generation.

### Install
From this repository:
```bash
python -m pip install .
veribiota --help
```

### JSON-only checks (Tier 1)
```bash
veribiota check-json --input 'veribiota_work/*.dag.json'
```

This validates DAGs against the normalized EditDAG schema
(`schema/veribiota.edit_dag.v1.json`) and enforces structural invariants
(acyclicity, root uniqueness, depth monotonicity, probability conservation).
No Lean or Lake is required.

### Lean-aware checks & suite generation (Tier 2)
```bash
veribiota lean-check --input 'veribiota_work/*.dag.json' \
  --out veribiota_work/

veribiota generate-suite \
  --input 'veribiota_work/*.dag.json' \
  --project Helix \
  --suite DAGs
```

`lean-check` emits `*.lean-check.json` summaries; `generate-suite` writes a Lean
module under `Biosim.VeriBiota.<Project>.<Suite>` plus a `Generated` aggregator
exposing `Generated.allDags`, which is then consumed by `lake exe veribiota-check`.
