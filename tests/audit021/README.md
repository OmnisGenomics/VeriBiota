# VERIBIOTA-021 | Diagnostic controls

Run the isolation workflow in a disposable checkout only. It generates two diagnostic sibling modules from the 020 worker to retain identical binding, channel capacity, publication validation and synchronization. The regular worker code remains intact. The artifact is for benchmarking only.

The audit_empty functions consume frontiers without touching the fields. The audit_scan functions compare every published value with the corresponding fixed initial value using the worker tolerance. This approximates the comparison traffic without RK2 work. Neither implements verification. The finish codes are 3 for a completed diagnostic, 4 for a detected difference and 1 for invalid input. Use each handle exclusively with its own function family. Never ship the diagnostic build.
