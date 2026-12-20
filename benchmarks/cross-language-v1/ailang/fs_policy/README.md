# Filesystem policy comparison

Use trusted executables and an existing private scratch directory. Run offline
with network and home access denied by the host. The fixtures are only checked.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/fs_policy/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/fs-policy.json"
```

The [six pairs](measure.py) exercise a pure function, a read, a write,
an unused permission, a disconnected writer and a write missing its effect.
The [receipt](local.json) records the source, request, tool and reply hashes,
including the diagnostic objects. The driver requires the pinned AILANG binary
and version, verifies its inputs again on exit and checks exact SEMAPRAX
diagnostic parity between standard and policy checks. AILANG's [filesystem
functions](https://github.com/sunholo-data/ailang/blob/11f45adfb22eefe0b1d62ac289d72b7bcd79a6cd/std/fs.ail#L21-L53)
use `FS` for both operations. Compare ordinary checker acceptance separately
from SEMAPRAX's extra [declaration policy](../../../../docs/FILESYSTEM-IO-V1.md#standalone-read-only-policy-check).
The flags, types and I/O carriers differ. No runtime permission or behavior
is established by this comparison.
