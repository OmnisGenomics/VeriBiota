# VERIBIOTA-005 · Partial pass

[Accuracy and byte comparison](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51639171641) · [Timing](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51639252729) · [Tested implementation](https://github.com/OmnisGenomics/VeriBiota/tree/b1b6b4a1eaa2fd0afb218f7bc7b4e7056e16f16b)

## Accuracy and reproducibility

Each native runner independently generated the same million distinct cases (seed 500052029, 100,000 per [003 stratum](../tests/audit003/reference.py)). The [driver](../tests/audit005/million.py) checked uniqueness within the suite. The set uses the established synthetic distributions and was not screened for overlaps with earlier runs.

Rust JSONL, Rust direct, default Lean and explicitly configured Lean each rejected 549,391 invalid cases and accepted 450,609 valid cases on both platforms. The four one-byte-per-case decision files and rational reference were compared byte for byte across systems. This tests decisions, not serialized diagnostics or the entire CLI.

- Input SHA-256 `9711f76b5d52a723df0610ad34fcea9cf89c630b2b8cf6466b34a845bca3db2a`
- Decision SHA-256 `63ed149ed0e4a2df79380d379372a77a19a9e2511b26d9d7669090ce0f1e7ab2`

## Runtime

[Benchmark](../tests/audit005/timing.rs) · [Raw pairs](../tests/audit005/timing-results.json) in seconds off, seconds on, percent change.

Release Rust, cached evaluator, one positivity and one strict total check. Median paired percentage change over 12 alternating-order pairs after warmup. Runtime columns are separate medians. The scalar workload resets after each 4,096 steps over 2,097,152 updates. The periodic spatial workload runs 4,096 steps and checks three global sums, including their reduction cost. It cannot detect all local violations. No disk I/O or parsing is timed. Hosted Linux and Windows machines may differ in hardware.

| OS | Sites | Interval | Off ms | On ms | Overhead % | Pairs below 5% of 12 |
|---|---:|---:|---:|---:|---:|---:|
| ubuntu-24.04 | 1 | 1 | 24.832 | 843.761 | 3296.99 | 0 |
| ubuntu-24.04 | 1 | 64 | 24.835 | 37.499 | 51.04 | 0 |
| ubuntu-24.04 | 1 | 512 | 24.89 | 26.486 | 6.38 | 0 |
| ubuntu-24.04 | 1 | 2048 | 24.806 | 25.253 | 1.82 | 12 |
| ubuntu-24.04 | 1 | 4096 | 24.778 | 25.048 | 1.08 | 12 |
| ubuntu-24.04 | 4096 | 1 | 58.213 | 73.688 | 26.64 | 0 |
| ubuntu-24.04 | 4096 | 4 | 57.7 | 61.626 | 6.79 | 0 |
| ubuntu-24.04 | 4096 | 16 | 57.739 | 58.756 | 1.78 | 12 |
| ubuntu-24.04 | 4096 | 64 | 57.786 | 58.012 | 0.5 | 12 |
| windows-2022 | 1 | 1 | 27.33 | 1887.936 | 6804.45 | 0 |
| windows-2022 | 1 | 64 | 27.357 | 56.217 | 105.57 | 0 |
| windows-2022 | 1 | 512 | 27.351 | 30.968 | 13.4 | 0 |
| windows-2022 | 1 | 2048 | 27.34 | 28.268 | 3.3 | 12 |
| windows-2022 | 1 | 4096 | 27.375 | 27.85 | 1.82 | 11 |
| windows-2022 | 4096 | 1 | 80.912 | 106.546 | 32.28 | 0 |
| windows-2022 | 4096 | 4 | 80.852 | 86.953 | 7.23 | 1 |
| windows-2022 | 4096 | 16 | 80.991 | 82.059 | 1.62 | 11 |
| windows-2022 | 4096 | 64 | 80.88 | 81.218 | 0.33 | 12 |

Every-step checking failed the under-5% goal in both simulations. Sampling at intervals of 2,048 scalar steps or 16 spatial steps met the median target on both systems. Skipped steps were unobserved. The exact million-case test scored every input regardless of these timing experiments. No performance claim for production Studio workloads follows from the synthetic timings.
