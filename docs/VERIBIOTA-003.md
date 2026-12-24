# VERIBIOTA-003 numerical qualification failed

[Second seed](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51631897001) tested 100,000 unique single-state inputs against [002](https://github.com/OmnisGenomics/VeriBiota/tree/18df86e9ef7cf035da393b6b066d8a248836b243). GitHub success means the measurement and replay completed. Zero-error qualification failed.

The [workflow](../.github/workflows/audit003.yml) builds the existing Lean engine and Rust evaluator with batch drivers and checks the source pin. [Python Fraction](../tests/audit003/reference.py) independently evaluates strict linear and positivity predicates over integers and binary fractions. Each row has three species. Inputs and verdicts were regenerated twice on one Linux runner and matched byte for byte. A separate local uniqueness check removed the group label and confirmed 100,000 distinct cases and the same input file digest.

FA counts invalid cases accepted. FR counts valid cases rejected. Rust direct and JSONL decisions matched on every case. Lean configured with the bundle baseline matched Rust on every case. Default Lean uses an empty runtime configuration. The last column compares that default to Rust.

| Group | Cases | Invalid | Rust FA | Rust FR | Default Lean FA | Default Lean FR | Disagreements |
|---|---:|---:|---:|---:|---:|---:|---:|
| counts | 10000 | 5000 | 0 | 0 | 0 | 0 | 0 |
| total | 100000 | 55004 | 2110 | 4789 | 6 | 21667 | 18994 |
| conc | 10000 | 3364 | 0 | 0 | 0 | 0 | 0 |
| absolute | 10000 | 4953 | 0 | 0 | 6 | 5046 | 5052 |
| relative | 10000 | 5090 | 0 | 0 | 0 | 4910 | 4910 |
| zero | 10000 | 4976 | 0 | 0 | 0 | 0 | 0 |
| signed | 10000 | 4988 | 0 | 0 | 0 | 5012 | 5012 |
| mixed_first | 10000 | 6666 | 0 | 0 | 0 | 0 | 0 |
| mixed_last | 10000 | 6666 | 0 | 0 | 0 | 0 | 0 |
| cancellation | 10000 | 6653 | 1639 | 1750 | 0 | 3347 | 3236 |
| product | 10000 | 6648 | 471 | 3039 | 0 | 3352 | 784 |

The two mixed groups exposed no missed decisive check in either order across 13,332 invalid rows. Internal execution of every Rust check was not instrumented. These targeted strata do not estimate production prevalence. This measures numerical APIs, excluding CLI metadata, malformed inputs, full simulations and cross-platform determinism.

## Reproducer

Zero-based case 90006 below has exact weighted difference 17 and required baseline 16. Rust and configured Lean both accepted it. Individually representable counts cannot guarantee exact weighted products or accumulation in binary64.

```json
{"schema":"veribiota.checks.v1","generatedAt":"2026-12-24T00:00:00Z","modelHash":"sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","toolchain":{"lean":"4.9.0","mathlib":"v4.9.0"},"canonicalization":{"scheme":"veribiota-canon-v1","newlineTerminated":true},"checks":[{"type":"lin_invariant","strict":true,"proofId":"audit","name":"balance","weights":{"A":17,"B":-17},"baseline":16,"tolerance":{"mode":"absolute","value":0}}],"species":["A","B","C"],"state":[2962114008989506,2962114008989505,76665],"channel":"counts","group":"product"}
```

Use checked integer accumulation for count products and sums with an exact comparison to the specified threshold. Make the declared baseline the Lean fallback when there is no runtime override. Preserve this seed and qualify a fresh holdout.

The [first seed](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51631685198) had three duplicate draws and 6,894 shared errors in 100,000 rows. Its results are separate.

## Second seed SHA-256

```
e5478b90d39276392b9317fb12042833bae589d6cc96015e89380ab4dbb438f3  cases
63c60ee9d0d5c0d49c2d497701c66ccce24f17adc61a4ec4bef9e8458d415165  cases.lean
4b60a45408b53e45b5b495cebaa39d2b2a81534c3598517aa2cbc7d6a3158543  cases.rust
```
