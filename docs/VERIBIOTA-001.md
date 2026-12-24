# VERIBIOTA-001 verification baseline

On December 24, 2026, the [Linux job](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51525998119/job/159240769193) built the unchanged [implementation](https://github.com/OmnisGenomics/VeriBiota/tree/6f815627d6f9ce442f0a50bdb3d6d0cce1abc25f) and ran the [38 fixtures](https://github.com/OmnisGenomics/VeriBiota/blob/75dd3fea41cda4bb51f31cfd026ca4daac2d89ef/tests/audit001/run.py). Both Rust passes produced identical per-case output. The workflow checked for implementation differences before building.

The compiled `veribiota verify results` accepted 14 of 14 numerical violations, 9 of 14 input-policy cases and all 10 valid controls. The 23 of 28 figure combines both negative groups under the audit's proposed admission rules. It is specific to these targeted synthetic cases and does not estimate production prevalence. The job succeeded because it measured outcomes without enforcing the desired verdicts.

Rust flagged 12 numerical violations. The CLI checked the evaluator process status without reading the flag. Rust missed a negative count when concentrations were also supplied and nonzero drift relative to a zero baseline. Rust also flagged two valid concentrations within or at tolerance. Propagating flags alone would reject those controls.

The input group requires exact state dimensions, channel and integral counts, a nonempty stream, matching metadata and resolvable weights. Some rules extend the documented contract. Rust clean means no violation reported, including for metadata delegated to Lean. Rust error means a nonzero process exit. CLI verdicts use process status.

| Group | Fixture | Rust | CLI |
|---|---|---|---|
| numeric | negative-count-0 | flag | accept |
| numeric | negative-conc-0 | flag | accept |
| numeric | negative-count-1 | flag | accept |
| numeric | negative-conc-1 | flag | accept |
| numeric | negative-count-2 | flag | accept |
| numeric | negative-conc-2 | flag | accept |
| numeric | late-negative | flag | accept |
| numeric | negative-count-with-conc | clean | accept |
| numeric | balance-up | flag | accept |
| numeric | balance-down | flag | accept |
| numeric | late-drift | flag | accept |
| numeric | relative-zero | clean | accept |
| numeric | relative-nonzero | flag | accept |
| numeric | named-balance | flag | accept |
| input | absent | clean | accept |
| input | empty | clean | accept |
| input | short | clean | accept |
| input | extra | clean | accept |
| input | fractional | clean | accept |
| input | wrong-channel | clean | accept |
| input | bad-number | error | reject |
| input | wrong-model | error | reject |
| input | wrong-digest | clean | reject |
| input | empty-stream | clean | reject |
| input | missing-weighted-state | clean | accept |
| input | unmapped-weight | clean | accept |
| input | invalid-weight | clean | reject |
| input | missing-map | clean | accept |
| valid | nonnegative | clean | accept |
| valid | zero | clean | accept |
| valid | balanced | clean | accept |
| valid | relative-zero-equal | clean | accept |
| valid | tolerated-conc | flag | accept |
| valid | tolerance-boundary | flag | accept |
| valid | positive-conc | clean | accept |
| valid | baseline-ten | clean | accept |
| valid | multiple | clean | accept |
| valid | named | clean | accept |

## CLI rejection evidence

- CLI bad-number reject 1  biosim-eval failed; unable to verify results.
- CLI wrong-model reject 1  modelHash mismatch
- CLI wrong-digest reject 3  checks digest mismatch
- CLI empty-stream reject 2  results file was empty
- CLI invalid-weight reject 4  Failed to parse checks: Weight for 'S' must be integer

## Reproduction

Use a clean checkout of the [audit commit](https://github.com/OmnisGenomics/VeriBiota/tree/75dd3fea41cda4bb51f31cfd026ca4daac2d89ef) with Rust, Python 3 and Elan installed. Run from the repository root.

```sh
cargo build --locked --manifest-path engine/biosim-checks/Cargo.toml --target-dir target --bin biosim-eval
elan toolchain install "$(cat lean-toolchain)"
lake exe cache get
lake build veribiota
python3 tests/audit001/run.py both
```
