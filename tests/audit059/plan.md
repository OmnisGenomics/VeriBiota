# VERIBIOTA-059 · Windows scheduling and memory access

## Primary qualification

Re-run the unchanged runtime058::qualify harness on fresh waves 8 and 9. Select the frozen Both policy (mode 6) before measurement. Retain all 28 workloads, both suites, Linux and Windows with ten jobs each, all eight controls and all 96 blocks per workload and job. No replacement or exclusion of unfavorable measurements. A single zero-error verifier must pass every workload with median overhead below 5% and interpolated p95 below 10% against the solver in the same block. Require at least 22% aggregate process CPU savings against Immediate, including inter-call costs in each panel. Use all valid, fault and scalar audits. No production changes or integration. Pause is a secondary control only.

## Standalone diagnostic

Focus on the four workload IDs missed by Pause on Windows B in 058 (8, 23, 24, 27). Run on each primary Windows host after its primary archive is uploaded. Independently run the same 20 schedules on one additional Windows VM, alternating which wave runs first across shards. That VM controls the guest environment across schedules. It is one host, and does not provide dedicated physical hardware. Use fixed affinity with the producer on the first available logical CPU. Compare a worker on the highest available CPU outside that guest core with a sibling logical CPU on the producer's own guest core. Alternate placement order by case, shard and wave. The guest topology does not guarantee physical placement.

Each target is bracketed by two fresh calls to the solver. Use the mean of these references and match the positions within small pairs. Each arm has 32 calls per workload, placement and schedule. Use balanced eight-way orders and the same per-schedule launch leads in both placements and on both sets of hosts. leads.json stores the first 32 mode-6 lead values from the matching Windows workloads and shards in 058 A/B, mapped to waves 8/9. This removes adaptive learning from the mechanism study. All new timings and reference calls are fresh.

1. Solver writes the entire history.
2. Publish adds progress stores while the worker is idle.
3. Final dispatches a worker that waits for the last frame with one unpark signal.
4. Periodic signals at completed frames 14, 20, 26 and 33, after dispatch. Early signals can coalesce. Counts measure issued signals, not context switches.
5. Spin follows every unit of published progress without reading data.
6. Private runs full replay and comparison against an immutable, precomputed copy while observing live progress.
7. Live uses the same polling and replay, reading newly produced data.
8. Both adds the frozen adaptive waiting policy on large cases.

The observer and private arms never certify a live history. Check each history and last state after its bracket, all counts and verdict codes, the immutable copy and independent replay. Compare late rates, time through production, time after production and scheduled cycles. Separate dispatch cost, wake frequency, polling, replay against private data, live history access, adaptive waiting and placement. Private versus live includes cache reuse and buffer layout effects. It does not identify a physical memory mechanism by itself. Use 4,000 resamples of complete jobs within suite for hosted late-rate changes. Treat fixed-host replication descriptively. Report diagnostic results separately from qualification.
