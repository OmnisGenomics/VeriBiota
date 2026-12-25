# Persistent live verification worker

The optional [C ABI](../engine/biosim-checks/include/spatial.h) moves numerical replay and frame notifications into the shared library. A worker owns one validated dense plan, reusable scratch space and a thread. It rejects reference caching, tiling, multiple internal workers and unsupported models. Use a separate worker for each independent producer. No calls on a single handle may overlap.

1. Create the worker once with the same JSON model as the [016 numerical interface](VERIBIOTA-016.md). Pass zero to choose the batch size automatically. A null return indicates failure.
2. Allocate a complete history for each species. Call begin with pointers in declaration order and lengths in doubles. Keep those allocations stable. The returned positive batch size controls the run. A zero result is an error.
3. Publish the cumulative number of complete frames after each batch, including frame zero in the count. End with the exact frame count. For 33 frames and batch size 8 the notifications are 8, 16, 24, 32 and 33. Once published, never change those frames before finish returns. The verifier reads them directly. A bounded queue of eight messages may block the producer if the verifier falls behind.
4. Always call finish after a successful begin, even on cancellation or publication failure. This waits for outstanding reads and returns 0 for agreement, 1 for invalid or incomplete input, or 2 for numerical mismatch. Only 0 passes. Do not use publish success as a verdict.
5. Reuse the worker with unchanged model inputs or release it exactly once. Freeing an active worker joins its thread. Keep the memory alive until that operation returns.

The automatic batch size is 12 frames up to 1,024 sites per species, 8 up to 8,192, and 4 above that, capped by frame count. These are experimental heuristics. A positive override up to 10,001 requests a fixed size. The host controls CPU placement. Calls operate on the producer's reported output, so the host is responsible for timestamps, buffer provenance and subsequent changes. Numerical tolerance and reaction support are unchanged.

See the [worker lifecycle tests](../tests/audit020/worker.py) for repeated clean and mutated runs, a truncated final batch, invalid notifications and cancellation.
