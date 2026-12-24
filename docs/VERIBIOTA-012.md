# VERIBIOTA-012 | Native batches and formula scaling

The Rust backend now accepts one dense matrix of concentrations or counts per call. Each row is a complete snapshot in declared species order. It returns ordered status bytes and keeps the active plan locked for the call. There are no timestamps or drift diagnostics on this path. Use a smaller batch or the existing scalar evaluator if detection latency matters.

## Python

Set VERIBIOTA_CHECKS_LIB to the absolute path of the matching native library before importing the adapter. Add adapters/python to PYTHONPATH. After initializing a bundle with the correct input order, pass a nonempty C-contiguous, aligned NumPy matrix with native float64 concentrations or int64 counts.

```python
import numpy as np
from veribiota_adapter import init_checks, eval_batch, batch_status

init_checks("checks.json")
states = np.array([[3., 4., 5.], [5., 12., 13.]], dtype=np.float64)
eval_batch(states)  # raise on any failed or unresolved row
codes = batch_status(states)  # inspect every row when diagnostics are needed
```

The C function veribiota_checks_batch returns -1 for rejected calls and 0 for completed calls. The latter does not certify the data. Inspect every output byte. Status 0 passes, 1 indicates an invalid row or domain error, 2 marks a violation, and 3 indicates an unresolved comparison. Only 0 passes verification. Caller-owned arrays must be disjoint and valid throughout the call. Initialization is process-global. A caller switching models must coordinate initialization with other users of the library. The new function is provided by the Rust library, not a substitute FFI stub.

## Optimization scope

* Ordered exact comparisons with structurally identical left sides, the same comparator and rational constant right sides retain the tightest bound. The aggregate verdict is unchanged. All original checks are parsed before optimization. Interval bounds remain separate so a looser unresolved result cannot be lost.
* Remaining repeated arithmetic subtrees can share work across comparisons within a row. The exact cache and each interval precision have separate storage. No results survive a row or channel change. Grouped exact islands in interval expressions remain opaque.
* Contiguous pairs of direct input comparisons using <= use four-lane AVX2 integer ordering on supported x86-64 hosts. Both signed zeros compare equal, and subnormal ordering is preserved. State finiteness is checked first. Unaligned loads are supported, tails and other hosts use scalar ordering. General arithmetic stays exact or interval-bound as before.

## Reproduction

Run tests/audit012/scaling.py with the 011 and 012 library paths, in that order. The script measures 100 preassembled snapshots with 21 rotating trials per method, excluding initialization and state construction. It also verifies 50 invalid and 50 valid rows per configuration against both scalar implementations. The three workloads test reducible thresholds, shared arithmetic with different coefficients, and independent column comparisons. The coefficient workload still requires distinct arithmetic per predicate.

The [Python tests](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51668919356) exercise both data types and all status codes and make each of 1,000 input lanes independently decide one row. Native validation also covers mixed aggregate checks, tails, signed zeros and invalid matrix dimensions.

## Results

All 5,105,000 prior cases passed. The [historical run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51668531474) matched all 21 files and passed 24 Rust tests per platform. The [native builds](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51668534802) passed 100,000 nonlinear samples and one million MPFR comparisons on each platform plus 5,000 composition tests on Linux. The [boundary run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51668537567) matched all one million previous adaptive decisions and precision tiers. These use the existing verification paths. Native matrix tests supplement them.

Linux x86-64, AVX2, median microseconds per 100 preassembled rows at 1,000 formulas

| Workload | 011 scalar | 012 scalar | 012 batch |
| --- | ---: | ---: | ---: |
| Nested limits | 25908.85 | 61.14 | 38.73 |
| Distinct coefficients on shared term | 49204.20 | 28986.73 | 28707.27 |
| Independent input comparisons | 9560.49 | 154.25 | 128.72 |

The first workload reduces to one meaningful bound. The second shows that eliminating the language boundary has little effect when distinct exact arithmetic dominates. No overall p95 simulation guarantee follows from these isolated measurements.
