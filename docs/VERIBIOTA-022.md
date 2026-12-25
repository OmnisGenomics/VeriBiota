# Adaptive live replay

Use veribiota_adaptive_new from the [spatial header](../engine/biosim-checks/include/spatial.h) with normalized spatial JSON and two distinct empty output slots. The constructor builds one plan. It rejects reference caching, explicit tiles and worker counts above one. No existing constructor changes its selection policy.

| Return | Handle | Integration |
|---|---|---|
| 0 | Neither | Initialization failed. Do not accept a result. |
| 1 | Spatial | Run the solver without publication hooks, then call veribiota_spatial_verify and free the spatial plan. |
| 2 | Worker | Publish completed batches using the count returned by begin. |
| 3 | Worker | Use the same worker API with four-frame batches. |

For either worker path follow the [ownership and synchronization rules](VERIBIOTA-020.md). Constructor tags are distinct from verification statuses. Always check the final verification status. Recreate the plan on input changes.

## Selection policy

The heuristic uses total scalar values per frame across species and the total RK2 substeps determined by the planner. It is fixed at initialization and never examines verdicts or timed runs. Models outside the dense kernel, histories of at most four frames, and workloads at or below 32,768 scalar updates use synchronous replay. Otherwise at least 32,768 values per frame select persistent four-frame streaming. Smaller frames use the same persistent worker with a batch targeting 32,768 doubles (256 KiB), rounded down and clamped to 4–12 frames, then capped at half the history rounded up. These are experimental thresholds, not a latency guarantee.
