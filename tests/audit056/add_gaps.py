"""Extend a disposable diagnostic checkout. Never run on a scoring job."""
from pathlib import Path
import hashlib

src = Path('engine/biosim-checks/src/spatial/runtime055.rs')
raw = src.read_bytes().replace(b'\r\n', b'\n')
assert hashlib.sha256(raw).hexdigest() == '92e6d821193f74dde0776fbd0d8a5f8b8f227de56c2449b0b57cd566a6711341'
src.write_bytes(raw + Path(__file__).with_name('gaps056.rs').read_bytes())
