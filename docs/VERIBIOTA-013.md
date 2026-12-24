# VERIBIOTA-013 | Adaptive arithmetic filtering

The checks grammar and [012 APIs](VERIBIOTA-012.md) are unchanged. Filtering is internal to the Rust evaluator. A filtered verdict requires a strict separation of bounds. The original rational implementation is retained as the final decision path for uncertain rational cases.

## Decision rules

* On x86-64 the filter checks the thread's MXCSR mode. It requires round-to-nearest, masked exceptions and gradual underflow. Other targets or modes skip these hardware filters. The existing 012 integer-order comparisons remain available.
* For finite binary64 inputs, the general rational filter propagates closed intervals. Constants with at most 53 bits per integer component can be represented as an enclosing quotient. Arithmetic rounds endpoints outward by one adjacent representable value after each basic operation. Multiplication and division take all four endpoint combinations. Division across zero, unsupported constants, power zero, nonfinite bounds and overlap all defer to exact arithmetic. A conservative bound on the unreduced integer size guards the existing 65,536-bit resource limit. Memoized ranges are local to a row. Mixed transcendental expressions retain the 011 adaptive path.
* For a squared difference of two input columns bounded above by a positive rational constant with at most 53 bits per component, plan construction brackets its square root by binary search on binary64 bit patterns using exact squared comparisons. For radius bounds L and H, a rounded absolute difference strictly below L certifies success. A value strictly above H certifies failure. This follows from monotonic rounding and representability of both bounds. At or between the bounds the implementation compares the exact squared difference with the original fraction. Direct input differences squared stay within the rational resource limit.
* Equal bounds on adjacent pairs of columns allow four-lane AVX2 comparisons, with exact evaluation of ambiguous lanes and scalar handling of tails. The vector path is specialized to this shape. General polynomial evaluation is not vectorized.

## Qualification

The [adversarial run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51669998845) checked 1,000,000 new cases against Python Fraction and the original Rust exact comparison. It also required matching Windows and Linux input digests, reference bytes, verdicts and per-case routing. Of 596,162 invalid and 403,838 valid inputs, all were classified correctly. The filter settled 441,308. Exact evaluation settled 558,692. The input mix targets ambiguity and is not a production frequency estimate.

The ten groups cover five squared-distance thresholds, cancellation, extreme products, small divisors, squared sums and rational constants. The vector test moves the decisive lane through two four-lane blocks. Separately, tests/audit013/modes.c passed 80 native Linux checks across 16 x86 floating-point modes. Compile with the Rust library and engine/biosim-checks/ffi header directory on the include path. This is numerical test evidence, not a formal proof.

[Adaptive boundary replay](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51669865074) and [function qualification](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51669863182) each cover a million reference comparisons. The latter also includes 100,000 nonlinear rows and 5,000 Linux-only composition tests. [Python batches](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51669867682) exercise the matrix interface. [Historical replay](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51669860296) covers three million distinct historical cases.

## Fallback cost

Run tests/audit013/fallback.py with the 012 and 013 shared library paths, in order. Each timed batch has 100 preassembled rows with 1,000 independent squared differences per row. The threshold is 10,000. The exact subtraction 100 minus 2^-50 rounds to 100, so the selected lanes require exact arithmetic. All rows pass and no early rejection saves work. The table reports 31-trial medians on one Linux x86-64 AVX2 machine in milliseconds.

| Exact fraction | 012 | 013 |
| ---: | ---: | ---: |
| 0% | 28.044 | 0.147 |
| 0.1% | 28.325 | 0.182 |
| 1% | 28.217 | 0.386 |
| 10% | 28.127 | 2.452 |
| 50% | 28.754 | 11.397 |
| 100% | 28.576 | 21.793 |

The timers exclude plan load, solver work and state capture. Distinct arithmetic that does not fit this vector shape can cost considerably more. On the 012 shared-coefficient benchmark at 1,000 formulas the 013 batch median was 5.62 ms, compared with 28.71 ms for the earlier 012 study. Neither a simulation-wide speedup nor a latency guarantee follows from these microbenchmarks.

All 5,105,000 regression cases and 1,000,000 new adversarial cases passed on the tested revision. All 21 historical output files matched across operating systems. The source revision for the runtime is 9e4d437ac0c9f5bdfd829c2603936203586ba48d.
