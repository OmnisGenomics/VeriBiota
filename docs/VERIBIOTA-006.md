# VERIBIOTA-006 · Accuracy passed, every-step overhead missed 5%

[Cross-platform qualification](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51643870262) used [this revision](https://github.com/OmnisGenomics/VeriBiota/tree/48978b85b6550d339efc101ac73605fad207d9fa). Rust precomputes the baseline and bound. Checked signed 128-bit arithmetic in units of 2^-64 handles exactly representable operands. If any operation cannot be represented exactly the entire calculation uses arbitrary precision. For integer drift the greatest permissible value is the floor of the exact bound on the same grid.

| Suite | Invalid rejected | Valid accepted | Errors |
|---|---:|---:|---:|
| Frozen 005 | 549,391 | 450,609 | 0 |
| Disjoint holdout 600062030 | 549,805 | 450,195 | 0 |

Both operating systems produced identical decision bytes for Rust direct and JSONL, default and configured Lean, and the Python rational oracle. The holdout excluded all frozen inputs and used the same ten strata. Local regeneration matched the CI case files. On each system 60,000 additional Rust probes matched wide arithmetic for verdict and absolute drift, with 32,026 native and 27,974 fallback cases. The performance tests time the evaluator separately from JSON parsing and exclude initialization.

## Spatial timing

4,096 sites over 4,096 steps. Global positivity and total only. No steps skipped. The percentages are medians of within-round ratios against each kernel's own unchecked baseline. Each row includes checking and aggregation.

| Kernel | Linux off/on ms | Linux overhead | Windows off/on ms | Windows overhead |
|---|---:|---:|---:|---:|
| Separate pass | 38.96 / 45.28 | 16.35% | 79.66 / 104.02 | 29.80% |
| Fused scalar | 38.96 / 46.20 | 18.59% | 79.66 / 94.26 | 18.44% |
| Fused AVX | 50.82 / 54.02 | 6.23% | 49.17 / 53.30 | 8.62% |
| Fused AVX groups of four | 39.72 / 42.43 | 6.95% | 39.53 / 42.93 | 8.46% |

The last variant met 5% in only 1/24 Linux and 2/24 Windows rounds. Its aggregation alone cost 4.86% and 4.59%. AVX kernels are experiments requiring supported x86-64 hardware. Untimed checks compared every state component to scalar arithmetic and every ordered reduction bit for bit. No incremental shortcut was assumed since sites can all change. The separate one-site workload cost 1,228.36% on Linux and 2,894.37% on Windows. Hosted runner hardware varies across jobs. No application-level speedup is established.

[Scalar](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51643944857) · [AVX](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51644278415) · [Grouped](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51644493057) · [Raw seconds](../tests/audit006/times.json)

Raw rows use 20 rotated rounds for time (off, separate sum, separate verified, fused sum, fused verified, first three only for one site) and 24 for vec and blk (off, separate verified, fused sum, fused verified). 
