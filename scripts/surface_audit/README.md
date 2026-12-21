# Live discovery and capability surface audit

[Check an installed CLI](CLI_COMPAT.md) for version, help and diagnostic response drift before using batch or session modes.

This standalone, read-only audit compares five explicitly selected
`std.int.decimal` stable IDs across the checked-in catalog, live exact `help
library <id>` responses, and a fresh `doc --json` of the source. The private
source snapshot appends an `app.main` returning zero because the source module is a
library. Both original and snapshot hashes are reported. The command checks
signatures, leading documentation, effect and contract facts, and exact
prerequisites. Unknown IDs and a near-prefix lookup must refuse. This is a
bounded subset of the library catalog. Backend conformance is outside its scope.

The capability matrix checks complete, missing and cross-family permits and
function effects for environment, argument and stdout builtins. All probes
stop at `check --json` without executing the program. Wrong grants must produce the compiler's missing-permit or
missing-use diagnostic; a nearby grant is not treated as an alias. Original
source, the compiler, catalog and script are hashed and rechecked.

Finally, two declaration-only checked functions contrast `fs.read` and
`filesystem.read`. Both are valid declared capabilities. The existing v1
manifest rejects `fs.read` as outside its closed vocabulary but
accepts `filesystem.read`. The accepted envelope is independently checked for
payload length and domain-separated digest, source digest, exact permit and
filesystem authority. These declarations do not perform a filesystem read,
and do not imply sandbox enforcement. The spellings remain distinct. An
additional `file_read_text` source is checked without execution. If its source
profile is admitted, its manifest must also refuse; otherwise the report marks
the actual-builtin probe unsupported and retains the diagnostic codes.

Use a trusted absolute compiler path and an existing external SSD scratch
directory. Temporary snapshots and output files stay below that directory.
Processes run serially.

```sh
SPX="$SPX" SEMAPRAX_AUDIT_SCRATCH="$SSD_SCRATCH" python3 -I -B -m unittest discover -s scripts/surface_audit -p test_audit.py
python3 -I -B scripts/surface_audit/audit.py --compiler "$SPX" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/surface-audit.json"
```

A successful report binds the compiler, script, catalog, source and live wire
hashes. It is local evidence and supplies no authority or permission to skip
other verification. A mismatch fails rather than publishing a partial report.


## Local observations

The [captured run](local.json) reconciled five of 879 catalog declarations
and ran eight grant checks. All three source forms below passed `check`.

| Source | Capability | v1 manifest |
| --- | --- | --- |
| Declaration only | `fs.read` | Refused |
| Declaration only | `filesystem.read` | Accepted |
| `file_read_text` | `fs.read` | Refused |

The last row means a successful source check can still leave an agent
without a v1 manifest. Treat that refusal as an unsupported projection.
Never rewrite the grant to make the manifest succeed.
