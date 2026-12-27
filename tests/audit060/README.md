# VERIBIOTA-060 · Wide qualification and workload 23

Open VERIBIOTA-060.html locally to explore all four panels, the CPU measurements and the workload 23 experiments. The HTML is self-contained. The original protocols are in plan.md, diagnostic.md and isolation.md. All changes are on experimental branches. Integration remains on hold.

[Qualification source](https://github.com/OmnisGenomics/VeriBiota/commit/69f3781baba52a5ce3cff9fc3268d8242af2e0ad) · [Suite A](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52041113764) · [Suite B](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52041113734) · [Diagnostic source](https://github.com/OmnisGenomics/VeriBiota/commit/adf6d3a557cebf256280b9b48625e22250a8e366) · [CPU and replay study](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52041332401) · [Completed-history source](https://github.com/OmnisGenomics/VeriBiota/commit/290379baab214642b04ad1d81ebbd8905b660e7c) · [Completed-history run](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52041847117)

## What determines the decision

Wide was the sole candidate selected in advance. In the original test harness it is mode 4. It uses progress polling up to 32,768 field values per frame. On larger workloads the worker can park and wake. The producer and worker run on different guest cores, as reported by each hosted VM. Physical core assignments are unknown.

Each of four qualification panels combines 10 jobs, with 28 synthetic workloads and 96 measurements per mode and workload per job. A and B label the schedules, not the order of execution. All 40 jobs count. Modes are Solver, Duplicate, Immediate, Spin, Wide, Early, Both and Pause in that order. The first two are unverified solver runs. IDs 0 and 8, and 7 and 9, have repeated inputs. These results measure repeated executions on known cases. They do not establish guarantees for different machines or inputs.

- Each overhead is 100 × (time / solver time − 1) with the solver in the same block. Each of the 112 workload and panel combinations must have median below 5% and p95 below 10%. Interpolation uses position 0.95 × (960 − 1) in zero-based order. Gates use exact unrounded ratios.
- Each panel must save at least 22% in aggregate process CPU relative to Immediate. A single ratio of sums includes all 26,880 calls per policy. Small cases use 48 pairs, with the gap charged to the second call. Each latency covers one call from initialized simulation to delivery of the verdict. Setup, worker creation, additional audits and repeat diagnostics are excluded.
- Every timed verified history must be accepted, every injected fault rejected and every separate bitwise audit exact. Timed checks use a 1e-10 absolute tolerance, require nonnegative values and reject nonfinite entries. Separate bitwise checks cover every distinct lead and readiness path encountered. Fault totals vary with the adaptive paths exercised. A repeated history or injected fault counts as an execution, not an independent application case.

## Reproduce the recorded scores

Extract the archive. With Python 3.11 or later and assertions enabled, run these commands from its root. All table calculations and independent checks use the Python standard library.

```sh
sha256sum -c SHA256SUMS.txt --quiet
python3 -B reproduce.py
python3 -B render_check.py
```

Verify the manifest before regenerating files. Text line endings may change across platforms. Browser checks are optional and require a local Chrome or Chromium installation. CHROME_BIN overrides the executable. Use --playwright if Python Playwright is installed and the browser requires that method. On Windows replace python3 with py -3. The raw measurements stay inside their original ZIP files.

For fresh timing, use the linked commits and the commands from the workflows in source. Start in engine/biosim-checks in a checkout with an x86-64 AVX2 CPU and at least two available cores. Use the qualification commit for the primary benchmark and the diagnostic commit for the study. This PowerShell example selects a single job.

```powershell
cargo test --release --locked --lib
python ../../tests/audit034/oracle.py
cargo test --release --locked --lib -- --ignored --exact spatial::edge32::power::tests::exact_oracle --nocapture
python ../../tests/audit055/build.py
$env:WAVE = '10'
$env:SHARD = '0'
./runtime055.exe --ignored --exact spatial::runtime058::qualify --nocapture
```

For diagnostics, replace the last test name with spatial::runtime060::study060 in the diagnostic checkout. On Linux set WAVE and SHARD in the environment and omit the .exe extension. Both studies use waves 10 and 11. Primary shards span 0–9, diagnostic shards 0–4. Only the two pinned qualification runs establish the reported decision.

## Evidence map

- wave0, wave1 diag and iso contain 62 original GitHub job archives. The provenance files include job summaries, run IDs, source commit IDs and GitHub archive digests. The source directory contains the four measurement workflows, the frozen runtime058 module, the new test harness, and the relevant Rust modules from the diagnostic commit. The complete repository and build dependencies are needed for new timing runs.
- panels.csv, workloads.csv, audits.csv and shapes.csv contain the main scores, per-workload results, correctness counts and fixture dimensions. jobs.csv and positions.csv assess job influence and pair positions for Wide and Both. crosscheck.csv and crosscheck_cases.csv independently recompute scores, schedule and learner state. The primary Rust harness also records additional controls and traces. Those do not enter the scores.
- stages.csv breaks down Wide's first crossing of the 10% limit by workload and job. The three stages are simulation, remaining worker time and final delivery. Worker time includes waiting and scheduling. The column worker_over counts calls first crossing while waiting for verification whose elapsed worker span alone reached 110% of solver time. Stage counts describe timing and cannot by themselves identify a cause.
- cpu_groups.csv, cpu_jobs.csv and cpu_sensitivity.csv cover the primary CPU evidence by size, job and resampled job mix. The observed counter increment is the greatest common divisor of recorded CPU values, not a calibrated timer resolution.
- blocks.csv, block_jobs.csv and block_detail.csv compare the inner per-call and outer 48-call measurements on the same invocations. Two windows per policy yield 96 calls per workload per job. Wide retains its learner between windows of a workload. Positive differences between outer and inner CPU include time between calls. Comparison with the primary measurement also changes the VM sample, mode ordering, memory reuse and pairing. This experiment cannot retroactively correct a failed primary CPU score.
- focus.csv and focus_jobs.csv compare the four arms on 23 and Transfer. Each target has its own preceding and following solver call. The reference is their mean. late_both uses the slower of those two baselines. The diagnostic harness measures 512 single targets per arm per job and scenario. work_median is the median producer counter through simulation in thread CPU nanoseconds on Linux and scheduled thread cycles on Windows. Worker spans include waiting. The same optimization can shorten replay but increase polling while the producer finishes.
- contrasts.csv shows each arm minus Wide in percentage points. Negative changes indicate improvement. The 95% ranges use ranks 100 and 3,900 from 4,000 resamples of the five same jobs with replacement in each panel. They are descriptive and unadjusted for multiple comparisons. The transfer case changes shape and initialization together while keeping the expression. It tests a limited form of generalization.
- diag_audits.csv records the additional live calls, reference solver counts, exact scalar matches and injected faults. The fused evaluator must run for both stages of every one of the 32 time steps when enabled. A thread-local flag selects it only in the separate test build. The AVX2 path matches a complete instruction sequence, preserves ordered powers and validates intermediate values. Expressions outside that pattern retain the original interpreter.

- isolated.csv and isolated_blocks.csv show the separate warm, completed-history control on one additional VM per OS. The averages over two calls per arm in each of 512 blocks determine that block’s relative change. Positive reductions mean faster replay. The producer marks all 33 frames available before replay. This isolates worker execution from live publication waits. The experiment cannot quantify end-to-end savings. Its source adds one test module declaration to runtime060.rs, archived as runtime_control.rs. Use the completed-history commit and test spatial::runtime060::isolation::complete_history for this control.
- solver_sensitivity.csv checks how much Wide's p95 varies if the duplicate solver call or the mean of both solvers replaces the official reference. The solver-only contrast helps quantify timing variability. Neither changes qualification. On the six smallest cases, Spin, Wide and Early have identical waiting and launch rules. They occupy different randomized positions.
- focus_by_os.csv pools late counts across the two suites by operating system. The paired change and its central 95% range use 4,000 resamples of five jobs from each suite separately, preserving the pairing of arms on each job. These exploratory summaries are descriptive. All four primary panels retain their original gates.

## Reading the raw rows

For primary JSONL, index 7 holds the eight mode records, index 9 the workload, index 12 the wave, indices 16–17 the exact and rejection counts repeated for that workload, and index 18 the block. Count the audit arrays once per workload and job. For diagnostic JSONL, each line begins with a record type. Each block holds 48 inner timing rows plus its outer CPU reading. Each target records the two references and the timed arm between them. Arms 0–3 are Wide, Fused, Delay and Combined. Scenario order alternates by shard and wave.

Timing row indices 0–2 are total wall, post-simulation wall and process CPU in ns. Index 3 is the verdict, 4 progress publications, 5 worker receipt offset, 7 values checked, 8 elapsed worker span, 10 launch offset, 11 progress at delayed launch and 12 lead in steps. Fields 14–21 include wait, learning and pair counters. For the small diagnostic targets only, slot 21 counts fused stage calls. The independent scorers validate schedule, counts and numeric estimates from these raw arrays.
