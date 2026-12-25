# VERIBIOTA-018 | Spatial backend selection

The [spatial JSON format](VERIBIOTA-016.md) accepts an optional top-level backend string. The default auto selects AVX-512F, then AVX2, then portable Rust. Explicit portable, avx2 and avx512 requests select that implementation on compatible hardware. Unsupported explicit requests and unknown values reject plan construction. The choice applies only to the dense grids described in [017](VERIBIOTA-017.md). Masked grids, membrane contacts, nonuniform rate coefficients and nonlinear laws retain the general evaluator.

For example, add `"backend":"avx2"` to a version 1 model to require AVX2 capability. Do not compile the whole library for a specific CPU when distributing portable builds. The architecture-specific code is isolated behind runtime checks. Cached and live evaluations share the same choice.

The Rust tests compare dense arithmetic with scalar replay across widths 2 through 36. The [dynamic-library test](../tests/audit018/dense.py) uses a separate Python reference, uneven initial values and nine widths including the endpoints of vector blocks. The test log identifies unsupported selections. CPU support varies between hosts. Performance comparisons on one CPU do not predict another CPU's timings.
