# VERIBIOTA-058 · Bounded pauses during verification

Open VERIBIOTA-058.html locally. The report embeds its data and works offline. The benchmark is experimental. No configuration was promoted into the production path.

## What was measured

[Implementation and protocol](https://github.com/OmnisGenomics/VeriBiota/commit/d76ead0e6f9be813605e4d906c91657ebe6b4fe0) · [Suite A](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52034555965) · [Suite B](https://github.com/OmnisGenomics/VeriBiota/actions/runs/52034556041)

The original plan.md is included. Pause was selected for qualification before timing. Both is the unchanged policy measured in the same blocks. Both uses the 32,768-value cutoff, caps the adaptive lead at ten frames on midsize requests and checks for readiness between small paired requests. Pause changes only the spin hints between progress observations. After four unsuccessful observations it uses up to four hints per miss within the same budget. No fixed sleep duration is inferred from a spin hint.

The two suites use different schedules. Each has ten Linux and ten Windows measurement jobs, plus one build per OS. Each job measures 96 blocks for each of 28 workload IDs. IDs 0 and 8 repeat the same problem shape, as do 7 and 9. Each ID remains a separate test. The suites are hosted runs. They cannot bound performance on every processor or scheduler.

The official comparison uses elapsed time through the final verdict relative to the solver in the same block. For every OS and suite, all 28 medians must be below 5% and all 28 interpolated p95 values below 10%. Sorting uses the unrounded ratios. The p95 index is 0.95 × (960 − 1), starting at zero. CPU savings must reach 22% separately in each panel, using summed process CPU against Immediate, including inter-call costs. A job's CPU saving is descriptive. The accuracy requirement is zero observed incorrect decisions. No job exclusion, alternative baseline, diagnostic result or resampling result changes the decision.

## Offline verification

Extract the entire folder. In that directory, run the following commands on Linux with Python 3.11 or newer. Keep assertions enabled. The analysis uses the standard library.

```sh
sha256sum -c SHA256SUMS.txt --quiet
python3 -B reproduce.py
python3 -B render_check.py
```

The optional final command needs a local Chrome or Chromium installation. Set CHROME_BIN to select a binary. Use the --playwright option for a headless shell with Python Playwright installed. On Windows use py -3 in place of python3. Check the distribution manifest before regenerating files. Different platforms can change the bytes of text files. The offline analysis re-scores the saved measurements and checks the audit evidence. Generating new timings or rerunning Rust requires the pinned source and the two runtime058 workflows in that repository.

## Data guide

- wave0 and wave1 correspond to A and B, using Rust wave IDs 6 and 7. Each contains 20 original primary ZIPs, ten Windows diagnostic ZIPs and provenance.json with run, commit, artifact digests, job IDs and selected log lines. The input ZIPs are used as delivered by GitHub Actions. Reproduction verifies their hashes, job identities, schedule, policy traces, publication counts, verdict types and audit totals.
- panels.csv gives the 32 policy summaries. workloads.csv contains 896 workload summaries, including solver and duplicate controls. A late call reaches at least 110% of its reference time. Production, worker and handoff identify the interval in which the limit was first reached. This ordering alone cannot identify the cause of a delay. Late counts complement the interpolated p95 test.
- audits.csv covers the six verifying modes. Positive histories are timed runs. Fault rejection and bitwise comparisons are distinct correctness audits over exercised execution paths. Counts are observations, not independent datasets. The observer never contributes to accuracy.
- primary_delta.csv and primary_jobs.csv compare Pause with Both on the same blocks. Resolved and introduced refer to late calls in only one of the two arms. Positive time and rate changes favor Both. Positive CPU savings changes favor Pause. Separate medians need not add up.
- primary_gates.csv and gate_pairs.csv use 4,000 resamples of complete jobs within each panel. All panels must pass individually to count as a joint pass. The range describes sensitivity to the sampled hosts. It is not a probability of success on future hardware. jobs.csv leaves one job out at a time. positions.csv splits the first and second calls of small pairs.
- diagnostic.csv and paired.csv cover the six Windows arms and the seven planned comparisons. Each of ten workload IDs has 96 targets per arm per job. The local denominator is the mean of solver calls immediately before and after a target, matched by position on small pairs. The stricter late_both count requires crossing the limit relative to each reference separately. refs_far counts reference pairs differing by at least 10% of the smaller value.
- The observer acknowledges progress without reading fields or verifying them. Full replay adds verification, memory traffic and possible changes in waiting behavior. The paired change is right minus left in percentage points relative to each arm’s local solver measurements. The cycles column uses scheduled producer cycles. The low and high ranks cover the central 95% of 4,000 whole-job resamples for the late-rate change. No multiple-comparison adjustment was applied. schedules.csv contains per-job diagnostic totals.
- independent.py reconstructs the primary policy state and scores by integer cross-products. Its results are in crosscheck.csv and crosscheck_cases.csv. inspect_controls.py independently verifies the diagnostic traces and their summary and paired tables.
- shapes.csv maps workload IDs to grid dimensions, field counts, progress units and repeated cases. worker.csv and worker_jobs.csv give the exploratory matched comparison based on 59,520 instrumented pairs. Both and Pause share a capped launch lead derived from Wide in this pass. The summaries count 160 calls per small workload per job and 24 per larger workload, so pooled estimates have different weights from the primary test. Read worker.py for definitions. Worker counters and registrations do not replace process CPU in qualification.
