"""Minimal Python adapter that streams simulation snapshots through libveribiota_checks."""

from __future__ import annotations

import ctypes as C
import os
from pathlib import Path
from typing import Iterable, Sequence


_LIB_PATH = os.environ.get("VERIBIOTA_CHECKS_LIB", "libbiosim_checks.so")
LIB = C.CDLL(_LIB_PATH)


class Snapshot(C.Structure):
    _fields_ = [
        ("t", C.c_double),
        ("counts", C.POINTER(C.c_longlong)),
        ("counts_len", C.c_size_t),
        ("conc", C.POINTER(C.c_double)),
        ("conc_len", C.c_size_t),
    ]


class Outcome(C.Structure):
    _fields_ = [
        ("t", C.c_double),
        ("any_neg", C.c_bool),
        ("violated", C.c_bool),
        ("max_abs_drift", C.c_double),
        ("max_rel_drift", C.c_double),
    ]


LIB.veribiota_checks_init.argtypes = [C.c_char_p, C.c_char_p, C.c_int]
LIB.veribiota_checks_init.restype = C.c_int
LIB.veribiota_checks_eval.argtypes = [C.POINTER(Snapshot), C.POINTER(Outcome)]
LIB.veribiota_checks_eval.restype = C.c_int


def init_checks(checks_path: str, sig_mode: int = 0) -> None:
    payload = Path(checks_path).read_text(encoding="utf-8").encode("utf-8")
    rc = LIB.veribiota_checks_init(None, C.c_char_p(payload), sig_mode)
    if rc != 0:
        raise RuntimeError("veribiota_checks_init failed")


def eval_stream(samples: Iterable[tuple[float, Sequence[float]]]) -> None:
    for t, conc in samples:
        arr = (C.c_double * len(conc))(*conc)
        snap = Snapshot(t, None, 0, arr, len(conc))
        out = Outcome()
        rc = LIB.veribiota_checks_eval(C.byref(snap), C.byref(out))
        if rc == 3:
            raise RuntimeError(f"Indeterminate check at t={t:.3f}")
        if rc not in (0, 2):
            raise RuntimeError(f"Evaluation failed at t={t:.3f}")
        if rc == 2 or out.violated:
            raise RuntimeError(
                f"Invariant violated at t={t:.3f}: abs={out.max_abs_drift:.3e} "
                f"rel={out.max_rel_drift:.3e}"
            )


def batch_status(values):
    """Return uint8 statuses. 0 pass, 1 invalid, 2 violated, 3 indeterminate.

    Pass a native-endian, aligned C-order NumPy matrix with one state per
    row. Do not mutate the input until this call returns. Only a zero status
    verifies a row. Use eval_batch for enforcement.
    """
    import numpy as np

    if type(values) is not np.ndarray or values.ndim != 2 or not values.size:
        raise ValueError("Expected a nonempty two-dimensional NumPy array")
    if values.dtype not in (np.dtype("float64"), np.dtype("int64")):
        raise TypeError("Expected native float64 concentrations or int64 counts")
    if not values.flags.c_contiguous or values.ctypes.data % 8:
        raise ValueError("Expected aligned C-contiguous input")
    fn = LIB.veribiota_checks_batch
    fn.argtypes = [C.c_void_p, C.c_size_t, C.c_size_t, C.c_int, C.c_void_p]
    fn.restype = C.c_int
    statuses = np.empty(values.shape[0], dtype=np.uint8)
    rc = fn(values.ctypes.data, *values.shape, int(values.dtype.kind == "i"), statuses.ctypes.data)
    if rc != 0:
        raise RuntimeError("Batch rejected. Check initialization and input width")
    return statuses


def eval_batch(values) -> None:
    """Require all rows to pass, raising with the first failed row index."""
    statuses = batch_status(values)
    if statuses.any():
        i = int((statuses != 0).argmax())
        reason = {1:"invalid input or domain", 2:"violation", 3:"indeterminate"}
        raise RuntimeError(f"Row {i}: {reason.get(int(statuses[i]), 'unknown verification error')}")


__all__ = ["init_checks", "eval_stream", "batch_status", "eval_batch", "Outcome"]
