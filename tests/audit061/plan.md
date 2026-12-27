# VERIBIOTA-061 · Generalized fusion and Windows variance

## Qualification

Select Fused (mode 5) before timing. Use Wide's existing adaptive scheduling and the test-only AVX2 evaluator on validated instructions. Match whole expression structures, with the original shared evaluator available on unsupported expressions. Require complete fusion coverage on all 28 benchmark cases. Check the invocation count per valid call, exact audit and fault run. The opt-in must remain off for all other modes except the secondary FusedBoth arm.

Use new schedules 12 and 13, labeled A and B. Each uses 10 Ubuntu and 10 Windows jobs. Pin simulation and replay to distinct guest cores. Each job runs the same 28 inputs and 96 blocks per case as in study 060. Use 48 pairs for small cases, charging all process CPU including the gap between calls. Retain the solver, duplicate, Immediate, Spin, Wide and Both baselines. Mode 7 applies the same fusion to Both. Compare modes 5 and 4 on the same machines in the same blocks. The schedules balance mode position and transitions. No discretionary exclusions, no winner substitution, no integration.

Require zero wrong decisions for valid and fault calls and zero discrepancies in bitwise audits. Score each of 112 workload and panel combinations on its 960 paired ratios. Require median overhead strictly below 5% and linearly interpolated p95 strictly below 10% against the same-block solver. Require at least 22% savings in total process CPU versus Immediate in each panel. Use unrounded results. Other analyses cannot change these decisions.

## Windows diagnostic

On every Windows job run a separate live experiment after primary collection. Start a new process, pin to the same guest cores, rotate workload order and compare Wide with Fused. Bracket each target by two calls of its own solver. Use the mean of the two references and separately count late calls against both. Analyze stages through simulation, through replay completion and final verdict delivery.

For IDs 0 and 8 cross the two producer expressions (ordered square or explicit product), the two compiled verifier expressions and the two execution modes. Require identical digests and exact reference histories. Share the producer, scratch and history allocations. Keep the two workers on the same selected worker core with the unused worker idle. Run 32 independently shuffled balanced eight-way cycles per job, 256 calls per combination. Inspect late-rate changes from switching producer or verifier from 0 to 8, averaged over the other factor. Report central 95% ranges across 4,000 complete-job resamples in each suite. Each verifier owns a separate workspace, so differences can include memory placement. This experiment tests repeatability and does not reconstruct any earlier host.

For 1, 2, 18, 23 and 26 run 48 cycles of ABBA or BAAB per job, totaling 96 calls per policy per workload, keeping separate Wide and Fused learning. Use individual calls throughout this diagnostic. All diagnostic observations stay outside qualification. All workloads use synthetic numerical fixtures.
