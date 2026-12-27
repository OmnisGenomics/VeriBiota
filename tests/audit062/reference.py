"""Recompute the ten VERIBIOTA-062 study histories from the numerical equations.

Run python -B reference.py beside crosscheck.py with NumPy installed. This
optional calculation reads no measurement data and writes no output files.
It compares the combined digest with crosscheck.SIGNATURES after reconstructing
each trajectory. The archive checks in crosscheck.py do not require NumPy.
"""
from hashlib import sha256
import json
from math import prod

import numpy as np


# Dimensions are (fields, z, y, x). Define them independently of the Rust
# harness, the experiment generator and the archive reader.
SHAPES = {
    22: (1, 15, 11, 21),
    23: (1, 13, 12, 15),
    28: (2, 11, 9, 17),
    29: (3, 13, 15, 19),
    30: (2, 16, 19, 29),
    31: (3, 17, 21, 23),
    32: (3, 19, 25, 31),
    33: (4, 23, 27, 29),
    34: (3, 18, 21, 27),
    35: (2, 21, 29, 31),
}


def power(x, exponent):
    """Evaluate ORDERED_POWER_V1 by scanning bits after the leading one."""
    if not 1 <= exponent <= 32:
        raise ValueError(exponent)
    y = x
    for bit in bin(exponent)[3:]:
        y = y * y
        if bit == "1":
            y = y * x
    return y


def stage(state, case, k):
    """One reflected endpoint stencil followed by ordered field updates."""
    p, q = 0.5, 0.25
    a, b, c, d = [*state] + [None] * (4 - len(state))
    halo = np.pad(state, ((0, 0), (1, 1), (1, 1), (1, 1)), mode="reflect")
    x = halo[:, 1:-1, 1:-1, :-2] + halo[:, 1:-1, 1:-1, 2:]
    y = halo[:, 1:-1, :-2, 1:-1] + halo[:, 1:-1, 2:, 1:-1]
    z = halo[:, :-2, 1:-1, 1:-1] + halo[:, 2:, 1:-1, 1:-1]
    slope = 0.25 * (x + y + z - 6.0 * state)

    def apply(rate, *changes):
        if not np.isfinite(rate).all() or np.any(rate < 0):
            raise ArithmeticError(f"Invalid irreversible rate in case {case}")
        for field, scale in enumerate(changes):
            if scale:
                slope[field] += scale * rate

    # Preserve the original binary64 evaluation order. Each expression reads
    # the same immutable stage input, even when a prior rate changed the slope.
    if case == 22:
        apply(k * a / (p + a * a), -1)
    elif case == 23:
        apply(q * power(p * a, 8) / (q + a), -1)
    elif case == 28:
        apply(k * power(b * p, 7) / (q + a), 1, -1)
    elif case == 29:
        apply(q * (c * b) / (p + a), 1, -1, -1)
        apply(k * a / (p + c * b), -1, 1)
    elif case == 30:
        apply(q * power(p * b, 16) / (p + a), 1, -1)
    elif case == 31:
        apply(p * power(q * (c + a), 7) / (q + b), -1, 1, -1)
    elif case == 32:
        apply(k * power(b, 2) / (q + c), 0, -1, 1)
        apply(q * c * a, -1, 1, -1)
    elif case == 33:
        apply(p * power(q * (d + b), 11), 1, -1, 0, -1)
        apply(k * c / (q + d), 1, 0, -1)
    elif case == 34:
        apply(k * power(p * c, 6) / (q + b), 0, 1, -1)
        apply(q * (a * b) / (p + c * c), -1, -1, 1)
    elif case == 35:
        apply(k * power(b * q, 9) / (p + a * a), 1, -1)
    else:
        raise ValueError(case)

    result = state + slope / 256.0
    if not np.isfinite(result).all() or np.any(result < 0):
        raise ArithmeticError(f"Invalid stage in case {case}")
    return result


def signatures(case):
    shape = SHAPES[case]
    indices = np.arange(prod(shape), dtype=np.int64).reshape(shape)
    state = 0.25 + ((7919 * indices + 123 + (case + 1) * 41) % 4096) / 4096.0
    sites = np.arange(prod(shape[1:]), dtype=np.int64).reshape(shape[1:])
    k = 0.125 + ((73 * sites + 17) % 512) / 2048.0
    history = [state]
    for _ in range(32):
        first = stage(state, case, k)
        second = stage(first, case, k)
        state = (state + second) * 0.5
        history.append(state)

    # The producer serializes field, frame, z, y, x. The replay serializes
    # frame, field, z, y, x. Both use little-endian IEEE 754 binary64 bytes.
    replay = np.stack(history).astype("<f8", copy=False)
    producer = replay.swapaxes(0, 1)
    return [sha256(array.tobytes(order="C")).hexdigest() for array in (producer, replay)]


def main():
    with np.errstate(over="raise", divide="raise", invalid="raise"):
        pairs = {case: signatures(case) for case in SHAPES}
    print("case producer_sha256 replay_sha256")
    for case, pair in pairs.items():
        print(case, *pair)
    raw = json.dumps(pairs, separators=(",", ":"), sort_keys=True).encode("ascii")
    digest = sha256(raw).hexdigest()
    from crosscheck import SIGNATURES
    if digest != SIGNATURES:
        raise SystemExit(f"Computed {digest}, expected {SIGNATURES}")
    print("Verified combined SHA-256", digest)


if __name__ == "__main__":
    main()
