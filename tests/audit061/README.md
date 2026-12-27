# VERIBIOTA-061 · Generalized expression fusion

Open VERIBIOTA-061.html in a browser for the qualification results, the comparison with Wide and the separate Windows experiment. The page works offline. Select a workload in the explorer to see its timing, launch-step comparison and sensitivity to the mix of jobs. The CSV tables work without a browser.

[Experimental commit](https://github.com/OmnisGenomics/VeriBiota/commit/2da9c3cbd185210a2fd4ab7ee0be7f449c021d1f) · [Suite A](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52044042328) · [Suite B](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52044042354) · [Preselected protocol](https://github.com/OmnisGenomics/VeriBiota/blob/2da9c3cbd185210a2fd4ab7ee0be7f449c021d1f/tests/audit061/plan.md)

## What changed

The test-only evaluator recognizes 21 complete instruction patterns, including the one previously tried on workload 23. It combines operations on four AVX2 lanes before writing their results. The matching rules use validated expressions and preserve operation order, exponent evaluation, intermediate checks and field addressing. Unmatched expressions continue through the existing evaluator. The opt-in is local to the verification thread. The production path stays unchanged.

The two schedules, 12 and 13, each cover ten hosted Ubuntu 24.04 jobs and ten hosted Windows Server 2022 jobs. Each job times all eight modes in balanced orders for 96 blocks on each of 28 synthetic workloads. IDs 0 and 8 have identical reference histories, as do 7 and 9. The schedules change order but reuse the same inputs. The benchmark pins production and replay to distinct guest cores. It cannot establish physical core placement. All 40 jobs count.

| Mode | Function |
| --- | --- |
| 0 Solver | Reference simulation without verification |
| 1 Duplicate | Second unverified measurement in the same block |
| 2 Immediate | Process CPU baseline with immediate verification |
| 3 Spin | Adaptive launch and polling |
| 4 Wide | Adaptive launch with parking available above 32,768 values |
| 5 Fused | Wide scheduling with the new evaluator, selected in advance |
| 6 Both | Wide with second-call readiness for small workloads and a 10-step cap for midsize workloads |
| 7 FusedBoth | Both scheduling with the new evaluator, exploratory |

## Decision rules

All 112 Fused workload and panel combinations must have median overhead below 5% and p95 below 10%. For each of the 960 calls, overhead is 100 × (elapsed time / solver time − 1) using its own block. The median averages the two central ratios. The p95 linearly interpolates at zero-based position 0.95 × 959. The decision uses exact unrounded values. A late call took at least 110% of solver time. A count of late calls alone cannot determine the interpolated p95.

Process CPU must fall by at least 22% relative to Immediate in each panel. The calculation is 100 × (1 − total Fused CPU / total Immediate CPU), with all 26,880 calls per policy per panel. Up to 16,384 values per frame, the benchmark runs 48 pairs of calls and charges the gap to the second call. Timing covers each simulation and its verdict. Setup, worker creation and separate audits stay outside the primary timing. Short Windows calls often read zero process CPU. The analysis retains every reading.

Each timed valid history must pass the verifier, each injected fault must fail, and each exact audit must show zero bitwise differences. Timed decisions use a 1e-10 absolute tolerance and require finite nonnegative data. Exact audits separately compare bits for each distinct launch lead and readiness path observed. Fault tests also cover observed learning probes and include changed values and NaNs. The number of such tests varies with the paths exercised. Counts represent executions on repeated fixtures. The benchmark asserts the expected fusion count on every scored, exact and fault run.

## Offline replay

Extract the ZIP and run these commands from its root using Python 3.11 or newer with assertions enabled.

```sh
sha256sum -c SHA256SUMS.txt --quiet
python3 -B reproduce.py
python3 -B render_check.py
```

The manifest verifies the shipped files before regeneration. The two sets of scoring checks use only the Python standard library. The optional browser check needs Chrome or Chromium. Set CHROME_BIN to override its location. Use --playwright with Python Playwright for browsers without --dump-dom support. On Windows, substitute py -3 for python3.

The original archives remain compressed in wave0 and wave1. Their provenance files include GitHub archive IDs, digests, job IDs, selected log lines and the measurement commit. The replay checks the digests, job coverage, fixture identities, guest topology, order of calls, launch decisions, fusion counts and audit totals. Independent scoring uses integer cross-products and an independent reconstruction of the launch learner. The report workflow collects the pinned runs, regenerates all scores twice, compares digests and exercises the report in a browser at two widths.

## Evidence map

- panels.csv, workloads.csv, shapes.csv, audits.csv and fusion.csv contain the qualification summaries, individual latency scores, fixture sizes, decision counts and primary evaluator invocations. crosscheck.csv and crosscheck_cases.csv hold the independent recalculations.
- jobs.csv, positions.csv and solver_sensitivity.csv show how individual jobs, pair position and alternative timing references affect the result. All are diagnostic. stages.csv partitions late calls by when they first crossed the limit, through simulation, through the end of worker replay, or during final delivery and accounting. The worker span includes waiting and any time descheduled. These timestamps cannot identify a cause by themselves.
- cpu_groups.csv and cpu_jobs.csv cover process CPU by size, ID and job. cpu_sensitivity.csv reports variation over 4,000 resamples of the ten complete jobs in each panel. The greatest common divisor of the observed CPU readings is descriptive. The analysis does not calibrate counter resolution.
- primary_contrasts.csv compares the same jobs and cases in Fused and Wide. Changes in late rate are Fused minus Wide in percentage points. Positive reductions mean less elapsed time or process CPU. Each policy learns its own launch lead. The column group identifies all calls, a size band or a workload ID.
- matched_groups.csv summarizes 59,520 extra pairs. Both arms use the launch step previously selected by Wide, with balanced policy order. The residual subtracts timed publication checks and waits from the elapsed worker span. It includes instrumentation, comparison and scheduling delays. Each change is a median of paired Fused minus Wide times. Each percentage reduction in residual time is a median of individual percentage reductions. The worker counter reduction compares sums including polling, in Linux thread CPU nanoseconds or Windows thread cycles. Per panel, each small ID contributes 1,600 pairs and each other ID contributes 240. Pooled results weight those observations equally. None of these instrumented repeats enters qualification.
- cross.csv and targets.csv contain the Windows diagnostics. The former crosses producer 0 or 8, verifier 0 or 8 and Wide or Fused in 32 balanced cycles per job with shared producer buffers. Each verifier owns a workspace on the same worker core, with only one active. A verifier effect could include memory placement. The latter reuses the diagonal combinations and adds 48 randomized ABBA or BAAB cycles per job for IDs 1, 2, 18, 23 and 26. Each target runs between two calls to its own solver. The reference is their mean. The late_both count uses the slower reference. These 60,160 targets and 120,320 solver calls ran in new processes on the same 20 Windows jobs after qualification. The target verdict uses the ordinary tolerance. Separate bitwise audits belong to qualification.
- effects.csv reports the late-rate change in percentage points when switching each expression from 0 to 8, averaging evenly over the other expression. The wins column counts jobs with fewer late calls under 8. All resampling ranges in this report use ranks 100 and 3,900 of 4,000 resamples of complete jobs drawn with replacement within each panel. Paired comparisons retain all arms together. These exploratory ranges describe sensitivity to the ten jobs and have no adjustment for multiple comparisons.

## Reading individual observations

In each part-J.jsonl record, index 7 holds eight mode rows, 9 the workload, 12 the schedule and 18 the block index. Count the exact and rejection arrays at indices 16 and 17 once per workload and job. Index 20 contains occasional final-frame traces. Index 21 holds separate matched repeats when present. Each probe-J.jsonl file starts with guest topology and contains six workload sections. Each target records cycle, producer, verifier, policy and three timing rows in chronological order.

In an ordinary row, indices 0, 1 and 2 are total wall time, time after simulation and process CPU in nanoseconds. Index 3 is the verdict, 4 the publication count, 5 the worker receipt offset, 7 values checked, 8 worker span, 10 launch offset and 12 the launch step. Index 14 records wait duration when enabled, 18 readiness attempts, 19 the charged gap and 23 the fused evaluator count. Instrumented repeats use different fields for counters. For example, index 23 holds scheduled worker time or cycles in these repeats.

## Fresh execution

Use a checkout of the linked measurement commit on an x86-64 AVX2 machine with at least two guest cores. The source directory contains the relevant Rust modules and workflows. A full checkout and dependencies are required to build. In engine/biosim-checks, this PowerShell example runs one Windows job.

```powershell
cargo test --release --locked --lib
python ../../tests/audit034/oracle.py
cargo test --release --locked --lib -- --ignored --exact spatial::edge32::power::tests::exact_oracle --nocapture
python ../../tests/audit055/build.py
$env:WAVE = '12'
$env:SHARD = '0'
./runtime055.exe --ignored --exact spatial::runtime061::qualify --nocapture
./runtime055.exe --ignored --exact spatial::runtime061::windows_study --nocapture
```

Select WAVE 12 or 13 and SHARD 0 through 9. On Linux set the same environment variables in the shell, omit the .exe extension and run only the qualify test after the build. New measurements can differ across hosts. Only the two pinned runs determine this study’s outcome.
