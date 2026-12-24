# VERIBIOTA-009 | Runtime expressions

Use the prebuilt veribiota-runtime and biosim-eval binaries from [the native build](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51660028466) in the same directory. From the repository root, with those binaries in the current directory, run

```sh
./veribiota-runtime verify results examples/expressions/checks.json examples/expressions/results.jsonl
```

To try a different check, edit the example JSON and run the command again. Both rows pass with `A^2+B^2 == C^2`. Changing the exponent on C to 3 fails. The example uses a placeholder model hash. For actual runs, bind the ordered species and model hash to the input, update checks digests and regenerate applicable signatures when checks change. This command verifies results and does not authenticate an author.

## Formula contract

The new check is a predicate. All predicates must hold on every supplied channel in every sample. For example, the following fields belong in a standard v1 checks bundle.

```json
{
  "species": ["X", "K", "Y"],
  "checks": [
    {"type":"expression", "formula":"K > 0"},
    {"type":"expression", "formula":"abs(Y - X^2/(K^2 + X^2)) <= 0.0001"}
  ]
}
```

* The species list declares the exact column order. Names used in formulas match `[A-Za-z_][A-Za-z0-9_]*` and are case sensitive. Multiple checks can share inputs. Constants can appear inline or in their own input columns.
* Use a single top-level comparator from `== != < <= > >=`. Use parentheses around arithmetic, explicit multiplication, unary minus, and the usual precedence. Exponentiation binds before negation. Powers require an unsigned integer literal from 0 to 32. Use parentheses to nest powers. Functions are `abs(x)`, `min(x,y)`, `max(x,y)`.
* Formula literals use digits and an optional fractional part with digits on both sides of the point. They represent exact decimals. Write `1/1000000` for one millionth. Scientific notation in formula text, transcendental functions, implicit multiplication and variable exponents are unsupported.
* State concentrations are exact rational interpretations of finite binary64 inputs. A concentration parsed from JSON 0.1 differs from the formula literal 0.1. Use an explicit tolerance when appropriate. Counts retain the existing inclusive ±2^53 limit.
* Each predicate is limited to 4096 ASCII bytes, 128 parser expression calls, nesting depth 32 and 128 digits per literal. Numerators and denominators are bounded at 65,536 bits. Fractions need not be reduced, and powers use a conservative bit estimate. Some expressions can therefore exceed a limit even when their final result is small.
* Missing names, malformed syntax, division by zero, zero to the zeroth power and exceeded limits fail verification. JSONL evaluation reports errors for undefined arithmetic. Direct snapshots signal a violation. Predicates produce a verdict only. Drift diagnostics continue to describe legacy linear checks.

## Integration

Rust callers construct `biosim_checks::Evaluator::from_json` once per bundle, then reuse it via `evaluate_counts`, `evaluate_conc` or `evaluate_jsonl`. Reload a changed bundle to replace the plans. The C ABI uses the same backend. The command-line wrapper starts one backend per invocation. Check its exit code. The lower-level biosim-eval helper can return success with a violated summary.

Lean reads and writes the formula and input order. The native runtime delegates execution to Rust. The standalone Lean evaluator returns a violation on unsupported expression checks. This feature does not issue theorem certificates, generate solver code, or infer equations from imported models. New combinations of supported operators require only bundle edits. New primitives require engine changes.

## Evidence

[Native builds](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51660028466) tested 100,000 nonlinear cases against Python Fraction, including 50,042 invalid cases. Both direct and JSONL verdicts matched on both platforms. The runs also passed 28 formula CLI controls, 38 prior CLI controls, 12 importer controls and the 100-step demo. A separate Linux run of tests/audit009/composition.py matched all 5,000 nested comparisons on the packaged biosim-eval executable.

| Native hosted runner | Median load | p95 load | p99 load | Mean reused sample |
| --- | ---: | ---: | ---: | ---: |
| Ubuntu 24.04 | 668 ns | 725 ns | 879 ns | 534 ns |
| Windows 2022 | 2,000 ns | 2,600 ns | 3,700 ns | 985 ns |

Timing uses one expression `A^2/(B^2+A^2) <= C`, 10,000 JSON bundle loads including drop, and 100,000 direct evaluations of a reused plan. These figures exclude process startup, file I/O and solver overhead.

[Three-million-case replay](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51660722135) at ed71920b21c03dc1bc324f8f6539bbc8ef480f25 passed on Ubuntu 24.04 and Windows 2022. All 21 files matched across systems. The earlier run stopped at an incorrect third generator path. The rerun used the original generators and verified each corpus SHA-256 before scoring.

| Cases | Valid accepted | Invalid rejected | Errors |
| --- | ---: | ---: | ---: |
| Frozen | 450,609 | 549,391 | 0 |
| Holdout | 450,195 | 549,805 | 0 |
| Fresh from 007 | 449,836 | 550,164 | 0 |
| Total | 1,350,640 | 1,649,360 | 0 |

Each corpus produced seven files per platform. The rational reference supplied the expected verdicts. Lean default and explicit baselines and Rust direct and JSONL evaluated the original checks. The test-only replay converted those checks to expression strings and compared both Rust paths directly to the same reference. These are three million distinct historical cases. Their agreement does not establish correctness for every possible expression. All 17 Rust tests including C ABI formula replacement passed on both systems.
