# VERIBIOTA-058 · Bounded pauses and concurrent replay

## Primary test

Select Pause (mode 7) in advance. Compare against the frozen Both policy (mode 6) in each block. Both replicates 055 mode 7, including the adaptive launch cap of 10 for midsize workloads and 1,024 readiness attempts between paired small requests. Pause changes only progress waits. The first four failed observations get one spin hint each. Subsequent misses get up to four, clipped to the existing spin budget. Both paths preserve the same release/acquire checks, waiter registration, abort and readiness behavior. Retain 0 Solver, 1 Duplicate, 2 Immediate, 3 Spin, 4 Wide and 5 Early. Retire the former Ready-only slot. No production changes.

Use fresh waves 6 and 7 with ten jobs per OS per wave. Keep the 28 frozen workloads, 96 histories per job per mode and workload, paired solver denominator, counterbalanced order, online learning, process CPU accounting including inter-call gaps and all correctness audits. Require median below 5% and p95 below 10% in every workload and OS/suite panel. Use linear interpolation at 0.95 × (n − 1). Require at least 22% aggregate process CPU savings against Immediate in each panel and zero observed decision errors. Keep every job. Report the candidate even if another policy wins. Do not integrate on these runs.

## Windows mechanism test

After uploading each primary archive, start a separate process using the same test binary. Include IDs 0, 8, 9, 14, 15, 19, 22, 23, 24 and 25. Compare six targets in balanced randomized rounds. Use the original solver, publication only, observer with normal or paused checks, and full replay with normal or paused checks. The observer accepts a command, waits for every progress unit and sends a distinct acknowledgement. It cannot read histories and never verifies. Match the launch delay on all four active arms to the recorded Both delay for that job, workload and history. Keep online learning disabled during this diagnostic. Retain the two-call readiness behavior on small cases. Audit every recorded history, final state, publication count and completion type.

Compare each target with the mean of a fresh solver call before and after it. On small cases use pairs and compare the same positions. Local overhead is 100 × (2T / (before + after) − 1). Compare treatments in the same randomized round, with separate local solver readings for each. Report paired overhead changes, production and remaining time, producer scheduled cycles, late rates and both reference choices. Resample whole jobs within each suite 4,000 times preserving all workload pairs. A change in polling can also change time spent waiting. The difference between observer and replay includes any interactions with computation and memory traffic. The diagnostic does not score a policy.

Use the complete primary result to decide qualification. The mechanism experiment and leave-one-job-out results cannot rescue it.
