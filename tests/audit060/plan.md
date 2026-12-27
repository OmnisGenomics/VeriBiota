# VERIBIOTA-060 · Fresh qualification of Wide

The only primary candidate is Wide, index 4 in the frozen runtime058::qualify harness. This selection precedes the fresh runs. Use the same code as 059 including all eight strategies, workloads, audits and guest-core separation. Use unobserved schedules 10 and 11, with ten shards on each of Linux and Windows per schedule. Score all 96 blocks per workload and job, with no discretionary exclusions.

Require zero decision errors and zero bitwise audit differences. All 28 workload IDs on every OS and suite must pass strict unrounded median <5% and linearly interpolated p95 <10% overhead against the solver in the same block. Require at least 22% savings in total measured process CPU versus Immediate separately in each of the four panels. Include gaps in paired small calls. Secondary policies cannot qualify on these measurements.

Run a separate study of longer homogeneous CPU blocks and worker changes targeting workload 23. These observations never replace the primary CPU or latency measurements. No change to production code or integration.
