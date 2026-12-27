# VERIBIOTA-059 · Worker placement and verification latency

Open VERIBIOTA-059.html locally for the interactive report. It embeds all displayed data. The study uses a test-only Rust harness. Production code and integration remain on hold.

## What decides qualification

[Main experiment](https://github.com/OmnisGenomics/VeriBiota/commit/dc546ba85068be617c3158dbab67c90248aa62ef) · [Suite A](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52037821018) · [Suite B](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52037821015) · [Fixed VM](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52037821012) · [Order check](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52037940033) · [Order check code](https://github.com/OmnisGenomics/VeriBiota/commit/80d7626d70555892ee7b0070950f76b4f76a7368)

Read plan.md and crossover.md for the commitments made before results. Both is the frozen policy from study 058, selected in advance for a fresh qualification run. The additional worker mechanisms are diagnostics. Results include every job, with no exclusions for speed, CPU family or timing variance.

The 40 measurement jobs use Ubuntu 24.04 or Windows Server 2022, with ten jobs per OS and suite. A panel is one OS and suite. In each job there are 28 workload IDs, 96 blocks per workload and eight timed strategies per block. The six verifying strategies run separate bitwise and fault audits over the exercised paths. IDs 0 and 8 repeat the same inputs, as do 7 and 9.

Overhead is 100 × (target time / solver time − 1), using the same block. A late call reaches at least 110% of solver time. At each of 112 checks, the median must be below 5% and the p95 below 10%. The exact comparison precedes rounding. Interpolation uses the zero-based position 0.95 × (960 − 1). CPU savings use the sum of process CPU in the panel against Immediate, including gaps within small-call pairs. Each panel needs at least 22% savings. Correctness requires zero observed wrong decisions.

## Reproduction

Extract the full archive. Run from its root with Python 3.11 or newer, assertions enabled. The scoring and independent checks use the standard library. Verify the archive before regenerating text files.

```sh
sha256sum -c SHA256SUMS.txt --quiet
python3 -B reproduce.py
python3 -B render_check.py
```

The last command is optional. It uses local Chrome or Chromium, with CHROME_BIN as an override. Use the --playwright switch for a headless shell with Python Playwright installed. On Windows use py -3 in place of python3. Raw ZIPs are read in place. Regeneration on another platform may produce different text line endings. Offline reproduction verifies the recorded decisions, trace invariants and scores. It does not generate new timings.

For fresh runs on a Windows machine, check out the main experiment commit. From engine/biosim-checks run the release tests and the following commands in PowerShell. The Rust test harness requires x86-64 AVX2. The placement experiment also requires access to a sibling logical CPU and another reported core.

```powershell
cargo test --release --locked --lib
python ../../tests/audit034/oracle.py
cargo test --release --locked --lib -- --ignored --exact spatial::edge32::power::tests::exact_oracle --nocapture
python ../../tests/audit055/build.py
python ../../tests/audit059/fixed.py
```

Use a clean checkout for fresh files. fixed.py runs the 20 Windows diagnostics on one machine. The primary qualification commands and WAVE and SHARD assignments are in the two runtime059 workflows in the source commit. The binary name runtime055 is inherited from the existing build helper.

## Data guide

- wave0 and wave1 correspond to suites A and B, using Rust wave IDs 8 and 9. Each contains 20 original primary ZIPs, ten diagnostic ZIPs and provenance.json. The other two original archives are fixed.zip and crossover.zip. Their metadata is in fixed.json and crossover.json. All four records retain artifact digests, job IDs, commit identities and selected test log lines.
- panels.csv and workloads.csv give the panel and workload scores. The columns production, worker and handoff count calls according to when they first passed the limit. Observing the time of a crossing does not uniquely identify its cause. The counterfactual columns producer_p95 and no_handoff_p95 stop the clock early.
- shapes.csv records dimensions and matched inputs. positions.csv splits the first and second calls for paired small requests. jobs.csv omits one job at a time for sensitivity analysis. audits.csv covers only verifying modes. crosscheck.csv and crosscheck_cases.csv give independently recomputed primary results using integer comparisons.
- diagnostic.csv reports the eight arms by host set, placement and workload. Each reference time is the arithmetic mean of two fresh solver runs bracketing the target, matched by call position. late_both requires a late call against each reference separately. Times in fields ending in _us are microseconds. All 20 schedules were run once across the hosted jobs and again on a single hosted VM. Each arm and placement has 2,560 observations per host set over four workloads. The repeats on the fixed VM are correlated. Neither guest CPU masks nor a dedicated VM guarantee control over physical processors or neighboring tenants.
- schedules.csv breaks out each of these schedules. paired.csv compares arms using right minus left. placement.csv compares Sibling minus Split. Time and scheduled producer cycle differences are medians of paired changes in percentage points. Worker cycles are raw thread cycle counts. Separate medians need not add up. Rate differences use percentage points. The central 95% ranges use ranks 100 and 3,900 of 4,000 complete-job resamples within suites. They are descriptive, without adjustment for multiple comparisons. Fixed-VM results have no host resampling range.
- In the main study, IDs 8 and 24 used Split first. IDs 23 and 27 used Sibling first. crossover.csv records a separate test of both orders on another Windows VM, using four matched schedules. Each change is still Sibling minus Split, grouped by the first placement. This check stays outside the primary and main diagnostic totals.
- Final and Periodic record one and four producer signals respectively. Signals may coalesce. Spin only observes progress. Private replays against an immutable precomputed history and follows live progress. It cannot validate new output. Live adds reads from the producer's current history. Differences include cache warmth, layout and concurrent access. Both re-enables the policy's adaptive waits for workload 27. Dispatch delays come from the first 32 recorded Both leads per Windows job and case in 058. The fixed inputs are stored in leads.json. All diagnostic timings and bracketing measurements are new.
- The main diagnostic contains 81,920 targets and 163,840 solver references. The order check adds 16,384 targets and 32,768 references. Diagnostic calls never enter qualification or correctness totals. The programs regenerate primary.json and diagnostics.json and validate the report against independently decoded measurements.

## Additional CPU analysis

After observing the Windows B CPU shortfall, we added an exploratory breakdown. cpu_jobs.csv gives per-job counts, elapsed process CPU in nanoseconds, the greatest common divisor of the observed CPU increments, and the saving with each job omitted. cpu_groups.csv splits the same data by workload and size. The small, midsize and large groups have at most 16,384, at most 32,768 and above 32,768 field values respectively, with no overlap. excess_ns is process CPU used by Both minus 78% of Immediate, so positive values represent a shortfall. Summing those values across sizes recovers the panel's shortfall. A counter reading of zero does not mean a call used no CPU. cpu_sensitivity.csv gives the central 95% of 4,000 resamples of ten whole jobs and the number meeting the CPU gate. This analysis is descriptive. It cannot recover individual sub-tick costs, and no job or negative contribution was removed.

## Time after dispatch

stages.csv gives an exploratory breakdown for Both in every primary workload and job. Among calls that first crossed the late limit while awaiting the worker, worker_over counts those whose worker interval alone already exceeded or equaled 110% of the solver's duration. worker_receipt_us and worker_remaining_us are the medians for that group of the time from attempted dispatch to receipt and from simulation completion to verdict. all_over and worker_span_p95 cover every call in the row. A worker interval starts at command receipt and includes waits and time off CPU. These observations cannot separate scheduling delay from computation or predict the effect of moving dispatch.
