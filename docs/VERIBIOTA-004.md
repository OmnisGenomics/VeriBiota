# VERIBIOTA-004 numerical qualification passed

[Linux run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51632645643) · [Tested revision](https://github.com/OmnisGenomics/VeriBiota/commit/5a20ffc6710401b05e1b314be1f56b82612c9c04) · [Prior findings](VERIBIOTA-003.md)

| Dataset | Invalid rejected | Valid accepted | Wrong verdicts |
|---|---:|---:|---:|
| Frozen 300032027 | 55,004 | 44,996 | 0 |
| Holdout 400042028 | 55,080 | 44,920 | 0 |

All four paths matched Python Fraction on every verdict. Rust direct and JSONL results agreed with Lean using both empty and explicitly populated runtime configurations. The frozen set previously produced 2,110 false accepts and 4,789 false rejects in Rust and configured Lean. Default Lean disagreements with Rust fell from 18,994 to zero. Both output streams replayed byte for byte on each dataset.

## Mechanism

Represent each finite binary64 operand in integer multiples of 2^-1074. Multiply by integer coefficients, accumulate and subtract the baseline in arbitrary precision. Compare relative tolerances by cross multiplication. Only display statistics use a rounded conversion. Lean uses the declared baseline unless an explicit runtime value exists. Rust retains its count input limit of 2^53 in magnitude. Exact evaluation starts after decoding and cannot recover input precision lost before that point.

## Evidence and scope

The [workflow](../.github/workflows/audit004.yml) froze the 001 and 003 harnesses against commit 4fb9de3e2c48d2d9d8c2f4e1e7dcbfb839b3de71. The [holdout](../tests/audit004/holdout.py) uses the same ten strata with a different seed. Separate local regeneration verified 100,000 unique holdout rows with zero previous overlap after removing group labels. SHA-256 digests matched CI.

- Frozen `e5478b90d39276392b9317fb12042833bae589d6cc96015e89380ab4dbb438f3`
- Holdout `5ee23b57bc2df88c092754edcbbd2af664c5424e54193b6390fac8a5cb41a093`

The 200,000 cases exercise numerical APIs on synthetic three-species snapshots. Separate checks passed for the 38 CLI cases, 13 Rust tests, Rust adapter build and default 100-step simulation. These results do not establish formal correctness, cross-platform behavior or runtime cost. Benchmark the cost of arbitrary precision before broad rollout.
