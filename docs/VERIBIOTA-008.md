# VERIBIOTA-008 · Independent builds and structural imports

[Timing and compatibility run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51656467514) compared 852bfe2 and c9f2989 on one Ubuntu 24.04 hosted runner using Lean 4.9.0. Each clean target had a separate worktree. Warm means an immediate rebuild without edits. One observation per target, with toolchain setup excluded.

| Target | Clean seconds | Warm seconds |
|---|---:|---:|
| Previous combined CLI | 726.387 | 3.219 |
| Importer | 3.348 | 0.304 |
| Runtime CLI | 8.765 | 0.299 |
| Both independent Lean tools together | 9.463 | 0.318 |
| Rust evaluator, release | 24.224 | — |

The old CLI additionally spent 68.069 seconds resolving dependencies and fetching the proof cache. Both new tools together avoided Mathlib and cut the Lean build by 98.70%. Including the unchanged Rust evaluator on both sides gives 750.611 vs 33.687 seconds of sequential builds, excluding the separate proof cache step. The combined CLI rebuilt incrementally in 9.646 seconds against existing dependency objects. Proof compilation itself has not been optimized. The checked-out source routes profile checks and environment argument overrides to the combined CLI.

[Native packages](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51656707141) used 9e17dfa with the Windows digest correction. Clean Lean pair builds took 6.784 s on Linux and 11.144 s on Windows. Separate Rust builds took 18.12 and 42.97 s. Both runners passed all 12 import tests and all 38 verification fixtures plus the 100-step demo. Linux also passed the combined CLI import suite, alignment example and theorem registry build in the timing run. 

The generic importer writes normalized model data and a digest-bound unsigned receipt only. It rejects conflicting evidence, signed import requests and requests for checks. It does not certify rate semantics. A model named sir-demo gets no special privileges. The demo writer no longer accepts external models. Discard historical SIR evidence attached to unrelated models. See [CLI usage](cli.md).
