# VERIBIOTA-056 replication plan

Freeze the runtime, fixtures, audits, build helper and timing protocol at 22e4cbd1a458a9c40316041ea897091814be7869. Suite A uses WAVE 2 and suite B uses WAVE 3 instead of 0 and 1, changing the existing workload rotation and randomized balanced schedules. Use 10 jobs on each OS per suite and all 96 histories for all 28 workloads. Keep all runners.

The sole primary candidate is mode 7 (Both). Retain the complete 055 comparison including Wide and Ready as controls. Evaluate both suites independently on Linux and Windows. The replication requires all 112 workload checks to pass, all four CPU checks to pass and zero incorrect decisions. No change of candidate after measurement.

For each workload and panel use the median and linearly interpolated p95 of the overhead relative to each matched solver time, strictly under 5% and 10% respectively. Compute process CPU savings against Immediate by summing process CPU for all measured requests in the panel. Require at least 22% savings per panel. Keep full paired CPU cost for the six small workloads.

Report IDs 9, 23, and 25 regardless of outcome. Assess sensitivity to the runner mix separately. An auxiliary experiment with artificial gaps between requests is excluded from qualification. No integration in this branch.
