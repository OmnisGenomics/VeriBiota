# VERIBIOTA-002 results verification

[Qualification run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51624478408) on [eac0449](https://github.com/OmnisGenomics/VeriBiota/commit/eac0449cf918bb89eb0bce31ad6d4b8c32fe5937) passed on December 24, 2026. The workflow compared the fixture directory to the [frozen baseline](./VERIBIOTA-001.md) before building. Reproduce with the same commands as the baseline on this revision.

The CLI rejected all 28 negative cases and accepted all 10 controls. False acceptances dropped from 23 to zero and Rust false positives from two to zero. Rust flagged all 14 numerical violations and rejected 13 input cases during validation. Lean checks the supplied digest separately. Rust clean on that row only means the numerical checks passed.

The default 100-step demo passed with a declared total of 1000 and an absolute tolerance of 0.000002 for three six-decimal serialized values. The [initial run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51622536044) measured approximately 0.000001 drift. No audit tolerance changed.

The test covers targeted synthetic cases. Runtime bundles with both positivity profiles accept either representation and check both when present. Omitted species order uses the legacy S, I, R layout. Counts must be JSON integers within ±2^53. The optional continuous demo flag that copies fractional values into counts is incompatible with this rule. No general proof of numerical accuracy follows from these cases.

| Group | Fixture | Rust | CLI |
|---|---|---|---|
| numeric | negative-count-0 | flag | reject |
| numeric | negative-conc-0 | flag | reject |
| numeric | negative-count-1 | flag | reject |
| numeric | negative-conc-1 | flag | reject |
| numeric | negative-count-2 | flag | reject |
| numeric | negative-conc-2 | flag | reject |
| numeric | late-negative | flag | reject |
| numeric | negative-count-with-conc | flag | reject |
| numeric | balance-up | flag | reject |
| numeric | balance-down | flag | reject |
| numeric | late-drift | flag | reject |
| numeric | relative-zero | flag | reject |
| numeric | relative-nonzero | flag | reject |
| numeric | named-balance | flag | reject |
| input | absent | error | reject |
| input | empty | error | reject |
| input | short | error | reject |
| input | extra | error | reject |
| input | fractional | error | reject |
| input | wrong-channel | error | reject |
| input | bad-number | error | reject |
| input | wrong-model | error | reject |
| input | wrong-digest | clean | reject |
| input | empty-stream | error | reject |
| input | missing-weighted-state | error | reject |
| input | unmapped-weight | error | reject |
| input | invalid-weight | error | reject |
| input | missing-map | error | reject |
| valid | nonnegative | clean | accept |
| valid | zero | clean | accept |
| valid | balanced | clean | accept |
| valid | relative-zero-equal | clean | accept |
| valid | tolerated-conc | clean | accept |
| valid | tolerance-boundary | clean | accept |
| valid | positive-conc | clean | accept |
| valid | baseline-ten | clean | accept |
| valid | multiple | clean | accept |
| valid | named | clean | accept |
