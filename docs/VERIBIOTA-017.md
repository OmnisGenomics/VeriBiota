# VERIBIOTA-017 | Live spatial replay

The [016 model and ABI](VERIBIOTA-016.md) are unchanged. Leave cache_reference false for live replay. Every invocation starts from the model's initial fields and advances both RK2 stages for each substep.

On x86-64 with AVX-512F, the planner can fuse a dense reflecting stencil, same-site linear reactions and Euler updates. All species must use complete isotropic endpoint grids with nonzero diffusion. Every reaction must be a product of one species and a parameter. Planning checks each input and output offset and requires the same coefficients at every site. Concentrations can vary freely. Other CPUs or models use the portable replay implementation. No global target CPU setting is required.

The first reader borrows plan-owned scratch storage. Concurrent calls allocate independent workspaces if the scratch lock is busy. The scratch data contains three state vectors and is overwritten before use. No histories or decisions are reused in live mode.

Run cargo test --release --locked from engine/biosim-checks. The grid tests compare the dispatched and portable implementations at widths 2 through 36, including nonuniform initial fields. A second test checks cross-species transfer, a changed coefficient in the last cell and a negative irreversible rate. On runners without AVX-512F the dispatch uses the portable code, so those tests alone do not establish vector execution.
