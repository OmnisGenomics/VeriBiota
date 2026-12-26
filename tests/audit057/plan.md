# VERIBIOTA-057 · Windows latency diagnosis

## Primary qualification

Freeze the 055 runtime, release build, 28 synthetic workloads, 96 histories per workload, controls and audits at 22e4cbd1a458a9c40316041ea897091814be7869. Select mode 7 (Both) in advance. Use WAVE 4 and 5, with ten jobs per OS per suite. Preserve the within-block solver reference. Every workload needs median below 5% and p95 below 10% in both suites on both operating systems. Require at least 22% savings against Immediate by total process CPU per OS and suite, including inter-call CPU. Require zero observed incorrect decisions. Retain every job. Diagnostic results cannot rescue or invalidate a complete primary score.

## Diagnostic design

Run only after qualification on each Windows VM. In the same build job, copy the original executable before compiling a separate diagnostic binary. Use the same 055 fixture hashes, replay worker, policy, timer fields and CPU placement. Test the six 056 misses (0, 14, 15, 22, 23, 24) and comparisons 9 and 25. Also run the twenty diagnostic schedules on a single additional Windows VM, alternating A/B order every shard. It provides a within-VM control, not twenty independent machines.

Bracket each target with a fresh original unverified solver observation immediately before and after. For small workloads, bracket each back-to-back pair with full solver pairs and match the position. The four targets are computation with no history copy, the standard unverified solver with the history, recording plus normal frame publication without dispatch, and fully verified Both. Counterbalance order in four-round cycles. Rotate the three independent output buffer groups. Check all final states, all recorded histories and every verification verdict after the bracket. Draw no conclusions about fault acceptance from a control without verification.

Use 100 × (2T / (before + after) − 1) as the local overhead. Report the solver target as the null control. Report both references separately and how often the target exceeds each by at least 10%. Within each round compare solver with computation alone, publication with solver, and Both with publication. Use the differences of local overheads in percentage points. Also compare the time to finish production alone and the remaining time through the verdict. Do not decompose a difference of p95 values as a sum of timing costs. Bootstrap whole Windows jobs within suites, keeping paired measurements together. The single VM is descriptive only.

All changes are experimental. No production integration.
