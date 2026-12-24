# Native spatial replay

The biosim-checks library exposes [three C functions](../engine/biosim-checks/include/spatial.h) alongside the existing exact evaluator. Build once with `cargo build --locked --release --lib` in engine/biosim-checks. No Python, C++ compiler, or Lean toolchain is needed at runtime.

Use validated, trusted input. The importer owns SBML parsing, units, time identity, domain names, and species order. This interface accepts a normalized version 1 JSON object. The Rust side maps contacts, constructs the reflecting stencil, parses arithmetic and advances from initial conditions with explicit two-stage SSP RK2. No solver callbacks or formula-specific builds are needed.

```json
{"version":1,"shape":[2,2,2],"spacing":[1,1,1],"endpoint":true,
 "labels":[1,1,1,1,1,1,1,1],"volumes":{"v":1},"interfaces":{},
 "species":[{"name":"a","domain":"v","initial":2,"diffusion":0}],
 "parameters":{"k":0.5,"q":1},
 "reactions":[{"domain":"v","formula":"k*a^2/(q+a)","changes":{"a":-1},"reversible":false}],
 "times":[0,0.125],"max_step":0.125}
```

* Shape and spacing use Z,Y,X. Labels and dense fields are flat with X fastest. Supply one history per species in declaration order, frames concatenated, including exact zeros outside each volume. Interfaces map names to two ordered volume names. Surface values follow contact faces along Z then Y then X, lexicographic lower grid point within each axis. Surface diffusion is unsupported.
* Initial fields and parameters accept scalars or flat arrays. Parameter arrays use the full reaction grid or the interface face order. Supply signed nonzero net stoichiometry. Formula operands are named species and parameters, with parentheses, binary + - * / and powers from 1 to 32. Use declared parameters for constants.
* Times must increase from zero. For each interval the step count is the ceiling of its duration times the larger of 1/max_step and 2 Dmax sum(1/h²)/0.8, at least one. Use the same timestamps and stepping convention as the solver.
* Rebuild the plan for any changed input. Verify compares every reported value at an absolute tolerance of 1e-10 and rejects negative or nonfinite samples. This is numerical replay without a proof or authentication. Use the existing exact APIs for rational predicates. Never treat an invalid plan or undefined result as a pass.


## Reference reuse

With the optional top-level JSON property `"cache_reference": true`, initialization advances the declared initial state once and saves every frame in a plan-owned buffer. This requires eight extra bytes per dense sample across all frames. Invalid steps fail initialization. Checking subsequent histories uses this immutable reference and the same tolerance. With the default false, the verifier computes the trajectory during each call. Never reuse a reference after changing inputs. Cache creation is part of the cost of the first check.

## Validation

The [Windows and Linux workflow](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51676525559) runs the Rust tests and calls the shared library from [a standalone test](../tests/audit016/parity.py). Each platform checked 128 generated trajectories in both modes and rejected 34,816 single-value changes. Python is a test dependency only. These tests compare verdicts against a scalar reference and provide no guarantee of bitwise agreement for arbitrary models.
