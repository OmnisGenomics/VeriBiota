# VERIBIOTA-011 | Adaptive precision and reusable evaluation

Use the same bundle and formula syntax as [010](VERIBIOTA-010.md). The verification command and exit codes are unchanged. The precision limit changes which comparisons can be resolved. For example, `sqrt(X) > 0` at X = 2^-900 now passes. At the smallest positive binary64 value the same check remains indeterminate.

## Implementation

* Exact-only formulas still use rational arithmetic. Binary inputs are reduced directly from their sign, exponent and significand. The simplification `sqrt(E^2) = abs(E)` keeps evaluation of E, including its domain checks. It can avoid a size limit from explicitly squaring E.
* A mixed predicate starts at 128 fractional bits, then retries unresolved comparisons at 256, 512 and 1024. The log series takes floor(P/3)+6 terms. The exponential and trigonometric series use degree 32 plus ceil((P-128)/6). After degree 32 the remainder bound decreases by at least a factor of 64 per additional term on the reduced domain. The log constant cache is separate for each precision. Domain errors remain failures. The existing argument range, resource limits and conservative unresolved status still apply.
* Within a predicate the compiler finds structurally identical non-leaf expressions and assigns reusable slots. Cached values are local to one row and precision. Exact subtrees inside an interval plan are opaque to the interval sharing pass. There is no sharing between different predicates.
* Rust callers can own a `PlanCache::new(capacity)`. Its LRU key is the full checks JSON including the species order. Only successful loads are cached. The capacity bounds entry count, not bytes. Lookup scans the entries. A zero capacity disables retention. Retained Arc handles remain valid after eviction. This cache is opt-in and does not persist across CLI invocations.

```rust
use biosim_checks::{PlanCache, Snapshot};

fn check(json: &str, cache: &mut PlanCache) -> anyhow::Result<()> {
    let plan = cache.load(json)?;
    let rows = [
        Snapshot { t: 0., counts: None, conc: Some(&[1., 2.]) },
        Snapshot { t: 1., counts: None, conc: Some(&[2., 3.]) },
    ];
    for outcome in plan.evaluate_batch(&rows) {
        anyhow::ensure!(!outcome.indeterminate, "unresolved at {}", outcome.t);
        anyhow::ensure!(!outcome.violated, "failed at {}", outcome.t);
    }
    Ok(())
}
```

Batch evaluation returns one ordered outcome per snapshot. It is a sequential API, without a new C ABI or a vectorization claim.

## Evidence

The boundary workload intentionally selects gaps below the original grid resolution. It includes 960,000 square roots of tiny positive inputs and 10,000 cases each of exp, natural log, sine and cosine near zero, with dyadic thresholds. Independent 1536-bit directed MPFR bounds had to settle every comparison. The probe checks the public batch path against the reference and separately records the first resolving precision. This distribution measures escalation behavior, not expected production frequency.

[Boundary qualification](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51666911913) resolved all 1,000,000 cases, with 500,370 passes and 499,630 rejections. Windows and Linux matched on inputs, reference, decisions and tier assignments.

| First resolving precision | Cases |
| --- | ---: |
| 128 | 0 |
| 256 | 324,674 |
| 512 | 333,147 |
| 1024 | 342,179 |
| Unresolved | 0 |

The same job measured a repeated term, four copies of sin(X)^2 in one sum. Across 10,000 evaluations, sharing reduced average per-row time from 40,202 to 10,502 ns on Linux and 108,284 to 28,320 ns on Windows. This microbenchmark isolates the effect on repeated work. Unique subtrees cannot benefit. Cache eviction and ordered batches are tested separately.

The [regression workflow](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51666908186) covers 1,000,000 MPFR tests, 100,000 nonlinear cases and 5,000 Linux-only composition checks. The [historical workflow](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51666904953) replays the original frozen, holdout and fresh sets through the original evaluators and translated formula checks.

All 5,105,000 cases passed. The historical run matched all 21 files across platforms. The previous million MPFR samples had no false accepts, false rejects or indeterminate verdicts on either system. All 21 Rust tests passed. The inherited rational example took 1.975 µs on Linux and 5.300 µs on Windows to load at p95, including plan construction and drop. Its reused direct evaluation averaged 318 ns and 527 ns respectively. These are single-expression microbenchmarks, not simulation timings.

An additional Linux CLI check confirmed that sqrt(X) > 0 at powers of two with exponents -150, -300 and -900 changed from unresolved in 010 to true in 011. At exponent -1074 both versions reported unresolved. This is bounded numerical verification and does not prove general mathematical equivalence.
