# VERIBIOTA-062 · Additional robustness tests

Run on ten fresh Ubuntu 24.04 and ten Windows Server 2022 jobs. Preserve the entire 061 evaluator, the solver formulas for 22 and 23 and the execution policies. Add a sibling test module generated from the pinned 061 harness. The primary replication has separate jobs and unchanged Rust sources. Extra measurements cannot change its result.

## Transfer

Use the eight new synthetic fixtures in fixtures.py, IDs 28 to 35. The first six exercise supported patterns, 34 combines supported and unsupported expressions and 35 tests complete fallback. Verify exact dispatch counts. Wave 17 uses the same eight arms and 96 calls per arm per workload per job, timing, order balancing, process CPU, bitwise and fault checks as the primary trial. Require agreement with independent replay. Score each new case on 960 ratios per operating system. Score CPU jointly over all eight cases for each OS.

## Sustained execution and CPU contention

Test IDs 22 and 23 on both platforms after transfer, in a new process. Rotate three conditions per ID across jobs. Quiet adds no load. Worker and Producer each run an independent competing process pinned to the designated guest logical CPU. The competitor works for about 5 ms and requests 15 ms sleep per burst. Record actual CPU, elapsed time and burst count. The duty target is nominal. Each solver is timed under the same assignment. Benchmark process CPU excludes the competitor.

Within each condition and case run a continuous series without requested rest. Warm up one pair per arm and then run 64 blocks of Solver, Immediate, Wide and Fused in randomized balanced cycles. Each arm runs 32 back-to-back pairs per block. Check every output and retain all 4,096 calls per arm per job, including scheduling stalls. Compare calls with the solver at the same position within their block. Sum each original pair's process CPU including the gap. Keep the outer CPU across 64 calls as a sensitivity check. Run bitwise and injected fault audits in each condition. Compare the first and last 16 blocks per job. This stress test intentionally changes the interleaving.

## Interpretation

Require zero incorrect decisions and zero bitwise discrepancies. Require median overhead below 5% and p95 below 10% on every Fused workload within each panel, with the original exact comparisons and interpolation. Require process CPU savings of at least 22% relative to Immediate per OS in transfer, and per OS and condition across 22 and 23 in stress. These two small workloads have a different CPU mix from the original 28. Report the reduced mix separately. Retain every job. Hold integration throughout.

## Technical rerun declared before replacement measurements

The [first auxiliary run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52047169495) had a Windows harness failure. A compound assertion required a positive process CPU delta, elapsed time and burst count for the external process. The background loop executes at least once and waits at least 15 ms. The original failure log did not print the three values. A zero CPU delta is the likely explanation. All eight transfer cases in that job had completed before the interruption. The workflow only archived complete jobs.

Rerun all 20 auxiliary jobs as one complete experiment. Use the same 5 ms work and 15 ms sleep schedule. Keep process CPU as observed, even if zero, and add an independent thread-work counter and elapsed burst time. Require actual scheduled work and at least one complete burst. Neither extra counter changes any qualification or CPU gate. Save partial raw observations on error. Keep the first run's original measurements and failure records separate, with no substitution, selection or pooling across attempts. The frozen 60-job replication stays unchanged.
