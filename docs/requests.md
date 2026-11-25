<!-- SPDX-License-Identifier: MIT -->
# Requests to sh2-python (found by the transcription)

Downstream never fixes behaviour (charter, "How change flows"). These go upstream; this
crate keeps the reference's behaviour until a fix arrives by repin.

## R1. A saved state does not continue identically in a fresh chip (cache on)

`ChipState` holds CCR but not the cache's contents: its 4 KB of line data, the 256 tags
and valid bits, the 64 LRU fields (`cache.py`; `Cache.state()` returns only `CCR`).
Nor does it hold the BSC's SDRAM bank state (open rows, `_ready`, `_pre_ok`) or the
chip's `_refresh_end`/`_bsc_due`. A state captured with the cache on and restored into
a new `SH7604` on the same memory therefore misses where the original hits. The
reference's own round-trip tests restore into the **same** chip, which keeps the cache,
so they pass. The methodology's save-state gate ("saves half way, loads into a fresh
console and must continue identically") cannot pass for a cached run.

Repro (sh2-python at 0d61a66, PyPy):

```python
import sys; sys.path[:0] = ["src", "benchmarks"]
import harness_speed
from sh2_python.harness import Harness

def run(chip, n):
    out = []
    for _ in range(n):
        if chip.pc == 0x11A:
            chip.pc = 0x100
        out.append(chip.step())
    return out

h = Harness(harness_speed.program()); c = h.chip; c.reset()
c._write(0xFFFFFFE8, 32, 0xA55A0000); c._write(0xFFFFFE92, 8, 0x11)  # WCR = 0, cache on
run(c, 1000)
s = c.capture_state()
h2 = Harness(harness_speed.program()); h2.high[:] = h.high; h2.low[:] = h.low
h2.chip.restore_state(s)
print(sum(run(c, 200)), sum(run(h2.chip, 200)))   # 267 295: not identical
```

Suggested: the cache module's state carries its arrays (and the BSC its bank state),
as the family's boards' save states do; a fresh-console round trip in the tests.
This crate transcribes whatever lands, and its lockstep already has a
`fresh_restore` operation (scripts/reference_trace.py) that compares the two cores'
fresh-console restores with each other.

## Notes (not requests)

- A 16-byte DMA unit with a TCR that is not a multiple of 4 wraps past 0 and runs
  about 2^22 transfers in one `step()` (HM 9.2.3 says to set 4 × the count; the chip's
  behaviour otherwise is not documented). Both cores agree; the fuzz generator keeps
  to multiples of 4 so its scenarios finish.
