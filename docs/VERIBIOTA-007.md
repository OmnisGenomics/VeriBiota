# VERIBIOTA-007 · Numerical pass, spatial timing target missed

[Accuracy](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51653622709) · [Global checks](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51652740857) · [Site checks](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51652932367) · [Raw timings and fault results](../tests/audit007/results.json)

The pinned 006 evaluator correctly rejected 1,649,360 invalid inputs and accepted 1,350,640 valid ones per path. Both Rust paths and both Lean configurations matched the independent rational reference. All 15 verdict and reference file comparisons passed between Linux and Windows. The first generation attempt stopped on an overlap assertion. Canonical digest matching now excludes both frozen sets before admission. The independently regenerated third input file matched SHA-256 bfe6395df86fd4ddc556f6057dba94cd0b9fb27d81af809051e4ca9ac1dca195.

Synthetic periodic AVX ring, every step, 24 rotated rounds. Overhead is median paired percent change versus the corresponding unchecked kernel. Site counts increase as step counts decrease from 4096 to 512, 192 and 96. Incremental accounting adds the reduced per-site changes to the previous total. Striped accounting sums four interleaved streams. Only ordered accumulation preserved serial sums bit for bit across the suite. Neither alternative improved median timing.

| Checks | OS | Sites | Ordered % | Striped % | Incremental % |
|---|---|---:|---:|---:|---:|
| Global | ubuntu-24.04 | 4096 | 7.26 | 7.85 | 14.71 |
| Global | ubuntu-24.04 | 32768 | 5.33 | 5.5 | 12.54 |
| Global | ubuntu-24.04 | 98304 | 3.44 | 4.34 | 10.36 |
| Global | ubuntu-24.04 | 195360 | 4.16 | 5.54 | 11.39 |
| Global | windows-2022 | 4096 | 9 | 12.11 | 19.36 |
| Global | windows-2022 | 32768 | 5.94 | 9.38 | 16.47 |
| Global | windows-2022 | 98304 | 5.74 | 9.24 | 15.82 |
| Global | windows-2022 | 195360 | 5.89 | 9.43 | 16.16 |
| Global + site | ubuntu-24.04 | 4096 | 15.5 | 19.1 | 24.09 |
| Global + site | ubuntu-24.04 | 32768 | 13.88 | 17.87 | 23.22 |
| Global + site | ubuntu-24.04 | 98304 | 13.51 | 18.33 | 22.54 |
| Global + site | ubuntu-24.04 | 195360 | 13.47 | 18.27 | 23.01 |
| Global + site | windows-2022 | 4096 | 17.44 | 20.96 | 25.49 |
| Global + site | windows-2022 | 32768 | 14.21 | 18.57 | 23.84 |
| Global + site | windows-2022 | 98304 | 14.12 | 18.94 | 23.38 |
| Global + site | windows-2022 | 195360 | 14.59 | 18.74 | 23.93 |

Per mode and OS, 64 steps at four sizes tested five independent pre-aggregation faults each. Global checks caught 1,024/1,280. All 256 compensated local negatives escaped. Adding per-site sign and unordered checks caught 1,280/1,280. Fault injection was excluded from timings. Tests cover added or lost mass, NaN, negative aggregate and a negative local value offset elsewhere in the same cell. They do not establish detection of arbitrary kinetic or post-aggregation errors. These experimental kernels did not change the production verifier.
