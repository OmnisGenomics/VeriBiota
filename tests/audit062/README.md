# VERIBIOTA-062 · Replication, transfer and sustained contention

Open VERIBIOTA-062.html for the interactive results. SUMMARY.md gives the decisions and exact audit totals in plain text. The scored experiments use 80 original runner ZIPs. The three studies have different workloads and different CPU denominators.

[Replication commit](https://github.com/OmnisGenomics/VeriBiota/commit/65be0f0ad7b6dd0b95da6ad9df113e432026a4b3) · [Suite A](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52046646660) · [Suite B](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52046646778) · [Suite C](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52046646643) · [Additional test source](https://github.com/OmnisGenomics/VeriBiota/commit/054e2f81339e794376ca4b01a224a25d4ad568e0) · [Transfer and contention](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52048611659)

The [first supplemental trial](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52047169495) stopped on some Windows jobs when a combined assertion on external process counters failed. The logs do not identify the individual failed counter. The protocol amendment in study.md precedes the full replacement run. It adds an independent measurement of scheduled thread work and elapsed burst time. The evaluator, scheduling and scoring rules stayed the same. The initial directory preserves its source, job records and all completed raw archives. See initial_jobs.csv for every status and initial_partial.csv for descriptive results on completed jobs. These observations are excluded from scoring.

## Decision

The two protocols are plan.md and study.md. The original Fused implementation at [061](https://github.com/OmnisGenomics/VeriBiota/commit/2da9c3cbd185210a2fd4ab7ee0be7f449c021d1f) and its 28-case scoring loop are unchanged. Each primary suite starts fresh builds on Ubuntu 24.04 and Windows Server 2022. The additional test module uses the same evaluator with new fixtures and a separate driver. All features remain test-only. The comparison includes every measurement job, with no automatic policy changes or outlier exclusions.

Each workload must stay strictly below 5% median and 10% p95 overhead. Overhead is 100 × (verified time / paired solver time − 1). Use linear interpolation at zero-based rank 0.95 × (n − 1). A late observation took at least 110% of solver time. Only the exact unrounded median and p95 determine a workload pass. The process CPU requirement is at least 22% savings relative to Immediate for each OS and suite or study condition. Compare sums over calls within a group, using 100 × (1 − CPU used / Immediate CPU). The clocks cover simulation through verdict. Setup and untimed correctness checks are excluded. Small workloads run in pairs and charge the full CPU gap to the second call. Windows counters can read zero on short calls. All readings count.

Every scored verifier call must accept the correct history. The timed decision uses the original 1e-10 absolute tolerance with finite nonnegative observations. Separate exact audits compare all scalars bit for bit. Fault tests include changed values and NaNs. The qualification and transfer loops test every observed launch lead and readiness path, and cover observed timing probe paths in their fault injections. The two sustained workloads use immediate launch without second-call readiness. All verdict, value count and dispatch checks must pass. Counts describe repeated executions on synthetic fixtures.

### Replication

Schedules 14, 15 and 16 correspond to A, B and C. The labels identify schedules and do not encode completion order. Ten jobs per schedule and OS run 28 workloads. Each workload receives 96 calls per mode per job, or 960 paired ratios per panel. The 168 latency checks and six CPU decisions use Fused alone. The original 061 trials are excluded. These repetitions reuse the known test data. The hosted guests do not reveal physical processor placement.

| Index | Policy | Role |
| --- | --- | --- |
| 0 | Solver | Simulation and recorded history without verification |
| 1 | Duplicate | Second solver for reference sensitivity |
| 2 | Immediate | CPU reference with immediate verification |
| 3 | Spin | Adaptive launch and polling |
| 4 | Wide | Adaptive launch, with parking available above 32,768 field values |
| 5 | Fused | Preselected candidate with Wide scheduling and AVX2 expression fusion |
| 6 | Both | Second-call readiness on small cases and a shorter midsize launch cap |
| 7 | FusedBoth | Both scheduling with fusion |

### Transfer

Each of 20 further jobs measures all eight policies on IDs 28–35. Across each OS the workload score again has 960 ratios. Each OS has its own eight-workload CPU denominator. The fixtures combine new dimensions and expressions, including different operands, powers and coefficients within the same supported numerical framework. Inputs 28–33 test full matching, 34 mixes matched and fallback execution and 35 tests full fallback. Per-call invocation checks keep these distinctions explicit. The additional Rust file is generated from the frozen harness by prepare.py with fixtures.py and soak.rs. An independent digest in crosscheck.py covers the expected producer and replay signatures.

### Sustained execution

The same 20 jobs then run a second process for IDs 22 and 23. Each job runs all three conditions with order rotated across jobs. Quiet adds no load. Worker pins an external process to the replay logical CPU. Producer pins it to the simulation logical CPU. The competitor requests 5 ms of work and 15 ms of sleep per burst. Its achieved duty can differ by OS and scheduler. Benchmark CPU excludes the separate process. loads.csv records measured process CPU, elapsed time, burst count, scheduled work in Windows cycles or Linux thread CPU nanoseconds, and time within bursts. Burst duration includes preemption. The process CPU clock can miss activity in short bursts. The stress tests require positive thread work and at least one complete burst for each loaded group.

Each condition runs 64 balanced blocks. Within a block, each of Solver, Immediate, Wide and Fused runs 64 consecutive calls. Each call is paired by ordinal position with a solver call in that block. This yields 40,960 Fused pairs per OS, case and condition. First and last quarters contain 10,240 calls each. Both measurements see the same designated load. Their exact preemption times can differ. A large percentage overhead may reflect a single descheduling event on a submillisecond reference. Read absolute solver and verdict times in stress.csv alongside percentages. Each series is a continuous burst of repeated calls, with no deliberate cooling interval. The experiment does not cover hours of operation.

The stress CPU gate pools just the two small cases under a single condition. Both use polling. Larger workloads that can sleep contribute to the 28-case and eight-case mixtures. Comparing the reduced CPU percentage with the full result as if they shared the same mix can be misleading. The extra outer CPU window includes all 64 calls and the test harness between pairs. It is an exploratory check only.

## Replay offline

Extract the archive. Run from its root using Python 3.11 or later with assertions enabled. No network or third-party packages are needed for scoring.

```sh
sha256sum -c SHA256SUMS.txt --quiet
python3 -B reproduce.py
python3 -B render_check.py
```

The first command checks the delivered files before regeneration. The last command is optional and requires Chrome or Chromium. Set CHROME_BIN to select a local executable or pass --playwright to use an installed Python Playwright package. Windows users can substitute py -3 for python3. The optional command python3 -B reference.py uses NumPy to reconstruct all ten supplemental producer and replay fingerprints from the numerical equations. The runner ZIPs stay compressed. The offline replay verifies the pinned sources, GitHub digests, job identities, schedules, host masks, replay and producer fingerprints, learner state, exact audits and invocation counts. The secondary decoders independently compare the calculated scores against the original observations. The report workflow replays the analysis twice, compares checksums and exercises the dashboard at mobile and desktop widths.

## Evidence guide

- wave0, wave1, wave2 and study contain the original runner archives and selected log records in provenance.json. The source directory includes the primary and auxiliary module declarations, the known harness, the generated supplemental harness, relevant evaluator code and the workflow definitions. archive.py is the pinned GitHub collector for a repository checkout.
- panels.csv, workloads.csv, shapes.csv, audits.csv and fusion.csv describe the primary trial. crosscheck.csv and crosscheck_cases.csv are independent reconstructions. jobs.csv and positions.csv cover leave-one-job-out scores and the positions in small pairs.
- jobsensitivity.csv reports the p95 gate after omitting each individual job or resampling whole jobs with replacement. For each panel the same 4,000 draws of ten jobs preserve every pair, case and mode together. The central range uses the 100th and 3,900th ordered results. These sensitivity summaries describe the observed jobs. They do not estimate a probability of passing on a new computer. The CPU resampling in cpu_sensitivity.csv uses the same job draws. solver_sensitivity.csv checks the alternate timing references.
- cpu_jobs.csv, cpu_groups.csv and stages.csv break down CPU and timing by job and workload. In a late call, the earliest observed point crossing the limit is simulation completion, remaining replay or wait, or final delivery and accounting. This partition does not assign a cause. The observed GCD of CPU readings is descriptive.
- primary_contrasts.csv pairs Fused with Wide using each policy's own adaptive launch. matched_groups.csv compares the extra instrumented repeats with the same launch step. The residual is worker wall time minus timed frame checks and waits. It includes computation, instrumentation and time descheduled. Percent reductions summarize paired ratios. Signed time changes show Fused minus Wide. Group summaries weight individual repeats equally. Workers report thread CPU nanoseconds on Linux and scheduled cycles on Windows.
- extra_cells.csv, extra_panels.csv, stress.csv and stress_panels.csv score the two supplemental trials separately. extra_jobs.csv, loads.csv and extra_audits.csv expose job influence, achieved duty and the separate correctness checks. The CPU column on individual workload rows is descriptive. Only the panel totals determine the CPU gate.
- stress_context.csv is exploratory. It compares the paired p95 with three further measures. Within each job, pair neighboring Solver blocks (0 with 1, 2 with 3 and so on) by call position, using both directions. This gives 40,960 correlated Solver-only ratios for checking variability. The block p95 uses 640 ratios of sums across 64 calls. Pooled elapsed overhead compares total timed call duration with the solver across the group. None of these substitutes for latency scoring or estimates a correction to subtract from p95. The diagnostic was added after inspecting the incomplete auxiliary trial.
- In the raw part-J and extra-J records, index 7 holds eight ordered mode rows, 9 the case, 12 the schedule and 18 the block. Count the arrays at 16 and 17 once per job and workload. Each ordinary timing row begins with total wall, post-simulation wall and process CPU in ns. Index 3 is the verdict, 5 worker receipt, 7 comparisons, 8 worker duration, 12 launch step and 23 fused invocation count. Instrumented repeat rows reuse some fields for counters.
- Each soak-J file starts with topology. Each group records case, condition, digests, elapsed time, external load, exact counts and rejected faults. Each subsequent arm record contains block, mode, outer CPU and 64 rows. Columns are total wall, post-simulation wall, process CPU, verdict, worker receipt, values checked, worker span, CPU gap and fusion count. Times use nanoseconds.

## New measurements

Use the relevant linked commit and full repository. Follow the archived YAML files on an AVX2 x86-64 host with two available guest cores. The primary Rust tests and qualification example run from engine/biosim-checks.

```powershell
cargo test --release --locked --lib
python ../../tests/audit034/oracle.py
cargo test --release --locked --lib -- --ignored --exact spatial::edge32::power::tests::exact_oracle --nocapture
python ../../tests/audit055/build.py
$env:WAVE = '14'
$env:SHARD = '0'
./runtime055.exe --ignored --exact spatial::runtime061::qualify --nocapture
```

For the auxiliary checkout generate the module from the repository root before building, using python -B tests/audit062/prepare.py engine/biosim-checks/src/spatial/runtime061.rs. Select wave 17 and replace the final test by spatial::runtime062::transfer followed by spatial::runtime062::soak in separate invocations. Shards are 0–9. On Linux use the equivalent environment variables and omit the .exe extension. Each job needs its own clean working directory. Fresh measurements must be recorded separately from the pinned results.
