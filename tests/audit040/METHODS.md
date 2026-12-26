# VERIBIOTA-040 | Replay decomposition

[Source](https://github.com/OmnisGenomics/VeriBiota/commit/1fa61b39ec119ddd05c2173cab97d73b4e798eb7) · [Suite A](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51897923493) · [Suite B](https://github.com/OmnisGenomics/VeriBiota/actions/runs/51897923510)

## Reproducing the analysis

Download the VERIBIOTA-040 archive and extract it. Keep the inner ZIPs compressed. Run `python report.py` with Python 3.10+ and assertions enabled from the extraction directory. The program uses only the standard library. It validates the captured metadata, archive hashes, fixture hashes, sequence balance and timing records before regenerating RESULTS.md and the CSVs. The included collect.py is only needed to obtain a new copy of the raw evidence with an authenticated GitHub CLI while the Actions artifacts are available.

## Acceptance

Only Edge35 checks the live producer against the replay engine. The other eleven modes are diagnostic controls. Qualification requires median overhead strictly below 5% and p95 strictly below 10% for a workload in each operating system and suite. No job is excluded. This diagnostic experiment leaves the additional 15% CPU savings target open. It changes no production path.

All 28 synthetic fixtures from 039 are frozen. The 22 original cases are IDs 0–21. Case 6 is the 32,768-voxel, three-field control. Case 23 has 2,340 sites and a single field. Each history includes the initial state and 32 RK2 steps. The solver implements fixture equations separately from the verifier's expression plan. The untimed bitwise comparison checks all values. Digests for the two layouts must separately match the 039 artifact from Linux shard 0 in suite A, pinned by archive SHA-256. Timed Edge35 uses the existing absolute tolerance of 1e−10 and a nonnegativity check. Six faults per field cover first and last sites at frame 0, NaNs at middle and last sites at frame 16 and changes at the first row end and last site at frame 32. All values must be visited even on rejection. Repeated histories test reproducibility on known inputs. They do not measure accuracy on unfamiliar models.

## Controls

One persistent worker per workload is pinned to a distinct core as reported by the guest OS. Neither exclusive physical cores nor particular cache levels are guaranteed on the hosts. All modes write the same solver history. After each timed history the harness checks it against the local producer reference. Only mode 11 can reject an incorrect live value. The byte counts describe logical accesses and give no direct measurement of hardware traffic.

| ID | Mode | Worker activity |
|---|---|---|
| 0 | Solver | No dispatch or publication |
| 1 | Duplicate | A second solver-only run in a separate position |
| 2 | Poll | Dispatch and wait on each publication without reading the data |
| 3–7 | Scratch arithmetic | AVX2 multiply and add on buffers of 16 KiB, 128 KiB, 512 KiB, 2 MiB and 8 MiB |
| 8 | 8 MiB XOR | The same load and store pattern as mode 7 with bitwise XOR in place of arithmetic |
| 9 | Generate | Run the full compiled state generator and expose each state to a compiler barrier, without scanning a reference |
| 10 | Private replay | Generate and compare against a worker-private history prepared before timing |
| 11 | Edge35 | Generate and compare against published live data |

Active modes use the same progress frontier and result channel. The producer publishes one, two or four segments per frame. The segment count increases above 32,768 and 65,536 values per frame. The worker checks progress at every corresponding boundary. Storage cannot be reused until the worker acknowledges completion.

Each scratch mode performs max(32, ceil(2V/1024)) blocks of 1,024 double-precision updates per frame, where V is the scalar count in a frame. Each block uses four-wide AVX2 loads and stores and a compiler barrier. The cursor starts at zero, advances in 8 KiB blocks and wraps at the specified active capacity. The smallest history traverses 1,056 blocks, enough to use every tested capacity. All six scratch modes execute the same number of updates for a workload. The buffer remains allocated between modes. Scratch work is divided across the producer's segments. Work duration can exceed production time, especially on small grids. Use the before-wait counts to distinguish producer delays from finishing the extra work. The scratch kernel differs from replay in layout, instruction mix and duration. Neither a decline in performance nor a reversal at a particular buffer size identifies a physical cache boundary.

## Measurements and analysis

Each suite has ten hosted jobs per platform. Eight cycles per case and job each contain twelve balanced sequences of all twelve modes. Each mode occupies each position and every ordered adjacent pair occurs once per cycle. Assignment and sequence order are shuffled deterministically by suite, shard and workload. This gives 96 observations per mode and workload in each job, 960 per panel and 107,520 per mode in all. The 40 measurement jobs are the units of resampling.

Timing covers initial dispatch, simulation, storage, progress signaling and waiting for the response. Allocation, warmup, import, model preparation, affinity setup, fault testing and reference checks are outside the timer. The producer records wall time immediately before sampling its pre-wait thread counter and awaiting the verdict. The counter probe occurs in every mode. Windows reports scheduled thread cycles and Linux reports thread CPU ns. The start counter also brackets the initial process CPU call. The final counter includes verdict waiting. Process CPU includes worker activity and may exceed wall time. Hardware placement, scheduling, clock frequency, cache misses and bandwidth saturation cannot be directly inferred from these counters.

Elapsed overhead is 100 × (mode time / paired solver time − 1). Exact rational ratios determine the median and linearly interpolated p95 at index 0.95 × (n − 1). Display results are rounded after scoring. Late counts use elapsed time at least 110% of the paired baseline. Before counts the subset already late when production finished. After counts the remainder that crossed the threshold during the final counter probe and verdict wait. PP denotes percentage points. The contrasts use 6,000 stratified paired resamples with replacement of the ten whole jobs per panel. Intervals are descriptive and unadjusted for multiple comparisons. The per-job omission results are a sensitivity check. They do not alter qualification.

## Files

- A and B contain raw job ZIPs and metadata with selected log extracts. Each part row contains shard, shape, fields, detected ISA, producer digest, cycle, order, timing array, CPU mask, model ID, replay digest, differences, wave, producer core mask and both CPU pins.
- The timing array is ordered by mode ID. Each entry contains elapsed ns, final interval ns, process CPU ns, verdict, publication count, worker receipt latency ns, full producer thread counter, work quantity, worker span ns and pre-wait producer thread counter. Quantity counts acquired markers in Poll, scalar updates in scratch and state values in generation and replay.
- panels.csv and summary.csv describe operating system and pooled results. latency.csv and runners.csv give model and job outcomes. job_counts.csv and topology.csv give job totals and placement. contrasts.csv and direct.csv give matched comparisons. omissions.csv contains all leave-one-job-out scores.
- runtime040.rs is the benchmark source. The complete crate and workflows are at the linked commit.
