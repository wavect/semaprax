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

## Runtime comparison with AILANG v1.3.0

The [runtime driver](runtime.py) extends the check-only study above.
Use a trusted current SEMAPRAX CLI and matching library on Unix. Build the
[helper](runtime.rs) against that library in a private checkout. The recorded
[run](runtime.json) pins the Darwin arm64 AILANG release and hashes the CLI,
helper and driver. The helper verifies the same source sent to the declaration
check, resolves it and runs the named function with an injected provider.
Use a fresh private SSD directory and a sandbox that denies network, home
access and writes outside that directory. The programs really read and write.

```sh
rustc --edition=2021 -L "dependency=$(dirname "$SPX_RLIB")" \
  --extern "semaprax=$SPX_RLIB" benchmarks/cross-language-v1/ailang/fs_policy/runtime.rs \
  -o "$SSD_TMP/fs-runtime"
python3 -I -B benchmarks/cross-language-v1/ailang/fs_policy/runtime.py \
  --compiler "$SPX" --helper "$SSD_TMP/fs-runtime" --ailang "$AILANG" \
  --scratch "$SSD_TMP" > "$SSD_TMP/runtime.json"
```

Every case gets separate empty directories for each tool. Reads expect the
single byte 0x41. The write destination must start absent because AILANG
can replace files while this SEMAPRAX operation creates a new file.
A successful write must leave exactly 0x41. A denied attempt must leave
no directory entry. The subtree cases exercise the SEMAPRAX provider alone.
The [review](../../../../docs/AILANG-THIRTY-SECOND-REVIEW.md) explains the
different meanings of a refused declaration and a refused runtime call.
