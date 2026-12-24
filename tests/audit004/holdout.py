"""Preserve strata and labels while drawing disjoint inputs from a new seed."""
import json
from pathlib import Path

src = Path('tests/audit003/reference.py').read_text().split('if sys.argv')[0]
# Reuse the generator's canonical keys, without adding prior keys to its stratum size.
assert src.count("if key in seen:") == 1
previous = set()
for seed in (300032026, 300032027, 400042028):
    current = set()
    code = src.replace('300032027', str(seed))
    if seed == 400042028:
        code = code.replace("if key in seen:", "if key in seen or key in previous or key in current:")
    ns = dict(previous=previous, current=current)
    exec(code.replace('seen.add(key)', 'seen.add(key); current.add(key)'), ns)
    for j in ns['generate']():
        if seed == 400042028:
            print(json.dumps(j,separators=(',',':')))
    if seed == 400042028:
        assert len(current)==100000 and current.isdisjoint(previous)
    previous.update(current)
