# VERIBIOTA-010 | Bounded real functions

Use the [009 bundle format](VERIBIOTA-009.md) with a new runtime and matching biosim-eval. An example check is

```json
{"type":"expression","formula":"abs(log(exp(X))-X) <= 0.000001"}
```

The parser now accepts natural log `log(x)`, `exp(x)`, `sin(x)` and `cos(x)` in radians, `sqrt(x)` and `pow(x,y)`. Use `pow(X,1/3)` for a fractional power of a positive X. Use the existing caret for nonnegative integer literal exponents through 32. Log and pow require positive inputs for the argument and base respectively. Square root accepts zero. Undefined domains cannot pass.

## Decisions

* Rust exposes an indeterminate flag. JSON summaries set it if any comparison could not be resolved. The legacy violated flag stays true for indeterminate results so older consumers fail closed. An aggregate can contain both unresolved and false predicates.
* The runtime returns exit status 5 for an unresolved summary. The C ABI returns 3 for an unresolved snapshot. Treat only status 0 as verified. Callers using the low-level biosim-eval helper must read its JSON summary. The text tally and existing adapter examples collapse uncertainty into failure.
* An overlap may be mathematically decidable. For example `sqrt(2)^2 == 2` and `exp(A) == exp(A)` can return indeterminate. No approximate equality is silently substituted. Choose tolerances justified by the model. The engine does not prove identities or produce Lean certificates.

## Arithmetic

Successful constant rational subexpressions are folded at load time. The planner groups maximal rational subtrees and evaluates them exactly before converting to enclosing intervals. Entirely rational predicates retain exact comparison. No cancellation rewrite can discard division by zero.

Intervals use arbitrary-size integer endpoints on a fixed grid of 2^-128. Multiplication and division round outwards. Square root uses integer square root and an upper endpoint correction. Log normalizes by a power of two and uses 48 terms of the atanh series with an explicit tail allowance. Exponential and trig functions halve arguments at most ten times to reach magnitude at most 1/2, evaluate degree 32 Taylor polynomials with an extra grid unit for remainder, then use squaring or double-angle identities. Fractional powers compose log, multiplication and exponential. Range limits, including magnitudes at or above 512 for exp, sin and cos, or bounds too wide to establish the comparison, can produce indeterminate. Near zero the absolute grid can swamp small inputs. There is no adaptive precision fallback.

## Qualification

[MPFR and native builds](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51664301367) used 125,000 comparisons per group. The independent generator rounded down and up in MPFR at 256 bits and required both bounds to settle the predicate. Each input used one of three thresholds, the binary64 conversion of the lower bound or either immediate neighbor. Exp inputs were in [-12,12], trig inputs in [-80,80] and positive inputs in [2^-12,2^12). The power groups used 0.5, 1.5 and -0.25. Each case ran through direct Rust and JSONL. The sample is intentionally bounded and does not measure uncertainty for arbitrary expressions.

[Historical replay](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51663558359) preserved 3,000,000 verdicts including 1,649,360 rejections. All 21 outputs matched across Windows and Linux. All 18 Rust tests passed on each platform. The additional 100,000 nonlinear checks passed on both systems and the 5,000 composition checks passed on Linux. Two unsupported-function controls were changed from exp to unknown, since exp is now supported. The numerical datasets were unchanged.

The [initial package run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51663686132) built both development packages. Its comparison step failed because Windows emitted a binary-mode marker in sha256sum output. Direct comparison confirmed that both reference and verdict files were identical. The corrected workflow compares raw digest bytes. The interval test corpus yielded 500,225 valid and 499,775 invalid results, with no false accepts, false rejects or unresolved decisions. The common verdict SHA-256 is `09b108674efb15535db7545f637896bec42e75f7ddedddd701f2a46136505577`.

The million-case runner took 38.525 seconds on Ubuntu and 84.725 seconds on Windows, including parsing thresholds, evaluating each row twice, JSON serialization and output. Reference generation is separate. The inherited 009 rational microbenchmark measured p95 plan loading at 1.032 and 2.500 microseconds respectively. Neither timing establishes end-to-end simulation overhead.
