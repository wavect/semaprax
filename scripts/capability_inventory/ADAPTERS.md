# Review host adapter bindings before integration

Use [adapter_review.py](adapter_review.py) to compare a standalone module
with an explicit baseline of permitted **declarations**. The baseline is a
review input. It never authorizes a host call. Running the tool requires a
trusted local compiler, a stable filesystem and private scratch space.

## Try it

Run from the repository root with absolute paths for `SPX` and `SSD_TMP`.
Use a fresh private directory. Review the first profile before keeping it as
a baseline. A changed candidate must not replace the baseline automatically.

```sh
tool=scripts/capability_inventory/adapter_review.py
set -- --compiler "$SPX" --scratch "$SSD_TMP"
source=examples/calculator-rust/callback.spx
python3 -I -B "$tool" "$@" --source "$source" > "$SSD_TMP/base.json"
python3 -I -B "$tool" "$@" --source "$source" --verify "$SSD_TMP/base.json"
python3 -I -B "$tool" "$@" --source "$source" --baseline "$SSD_TMP/base.json"
```

Changing the callback's failure domain leaves its effect set empty. A token
list alone cannot distinguish the two contracts. Run the following in a
shell that permits an expected nonzero status. Both comparisons exit 1.

```sh
sed 's/calculator.callback.v1/calculator.callback.v2/' "$source" > "$SSD_TMP/edit.spx"
set -- "$@" --source "$SSD_TMP/edit.spx" --baseline "$SSD_TMP/base.json" --compact
python3 -I -B "$tool" "$@" > "$SSD_TMP/delta.json"
python3 -I -B "$tool" "$@" --verify "$SSD_TMP/delta.json"
```

The compact change for `calculator.callback.adjust` is
`{"contract":["failure"]}`. Omit `--compact` for the full old and new
binding. For an authority change, repeat with [lifecycle.spx](../../examples/lifecycle.spx)
and replace both instances of `platform.token.release` with
`platform.token.audit`. The uncalled imported finalizer is part of the review.

## Interpret the comparison

The profile (`semaprax.adapter-profile.v1`) records the module name,
source and graph digests, graph schema and revision, compiler and analysis
tool digests, and one binding per persistent import identity. Each digest
covers the identity, import key, owner, native Rust flag, exact declared
effects, required authority, interface permits and contract. The contract
includes the interface and import names, ordered parameters with ownership
and failure consumption, result publication and transfer rules, failure
normalization, and associated imported drop IDs with resource owners.

The comparison (`semaprax.adapter-review.v1`) binds the exact baseline bytes
and the generated candidate's digest. `changes` lists only affected IDs.

- `missing` means the live import has no baseline binding. `surplus` means
  the baseline still has a binding that the live module lacks.
- `retargeted` lists changed binding fields. The compiler currently selects
  the import key from the stable ID. A changed ID appears as a removal and
  addition. Moving a preserved ID between interfaces changes its owner.
- `contract` names changed contract fields. An identical signature with a
  different failure domain still triggers review.
- `effects`, `required_authority` and `interface_permits` are compared
  separately. `excess` contains live tokens absent from the baseline.
  `shortfall` contains baseline tokens absent from the live declaration.
  The current compiler derives required authority from effects. Prefixes
  never act as wildcards and `fs.read` never stands for `filesystem.read`.
- Module rename alone sets `module_changed` and fails the comparison.
  Source or compiler changes alone affect evidence digests and invalidate
  old receipts. They do not turn identical declared bindings into mismatches.

Exit 0 means candidate produced or exact match. Exit 1 means a valid review
found differences, including when verifying an identical mismatch receipt.
Exit 2 means refusal with no report. `--max-bytes N` bounds the complete
response including trailing LF from 1 through 4 MiB (default 4 MiB).
No truncated profile or partial list is emitted. A compact response still
binds the complete candidate. `--verify` requires the exact regenerated
output from current caller inputs.

## Scope and trust

The tool accepts checked module graphs v10 and v25 containing only functions,
the compiler-owned Option and Result prelude, explicitly identified
interfaces and imports, resources and drops. Unknown
profiles and unsupported declarations refuse. The entire declared adapter
surface is compared, including imports that have no static call site.
Unused interface permits on interfaces with no imports, module permits and
ordinary function effects are outside this comparison. Use the
[capability inventory](README.md) for declaration-wide evidence on its
supported schemas. No execution, target compatibility, availability,
runtime enforcement or actual use is inferred.

The compiler runs `graph` twice on an immutable copy, up to 1 MiB source,
16 MiB graph and 4,096 nodes. Inputs and tools are rechecked. This does
not detect every transient substitution. The baseline is operator-selected
data and can be reauthored. Its row digests detect inconsistent edits and do
not authenticate a publisher. Replay any historical baseline with its own
trusted source and compiler before relying on its provenance. No embedded
path selects an input, executable or library.

```sh
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/capability_inventory -p test_adapter_review.py -v
```
