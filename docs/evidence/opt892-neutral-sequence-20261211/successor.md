# Narrower multi-suffix selection

Status: retained evidence; the recorded scope and qualification below apply.

Audience: compiler contributors, tool authors, and reviewers.

The multi-suffix caller already knows that the prefix count is one and that
there are at least two suffixes. The successor removes the repeated count
queries and uses place matches for the suffix enum fields. The selector
saves 40 bytes and each reached suffix probe saves 24 bytes on arm64 macOS.
The probe pays for both new local discriminants. The reservation calls,
Vec emptiness check, work order, and general emitter remain the same.

| Fixture | General emitter control | Immediate shipping receiver | Narrowed receiver |
| --- | ---: | ---: | ---: |
| Two suffixes | 63,112 | 61,750 | 61,662 |
| Repeated eight suffixes | 268,469 | 257,633 | 257,169 |
| Repeated three suffixes with a flat tail | 125,821 | 132,469 | 132,245 |

The added flat-tail control checks exact and one-byte-short limits at zero
and 128-byte floors and catches sticky refusal before teardown. Existing
selectors cover every work cut and the complete original source inverse.
All six passed. The five original logs from the successor differ from the
[measured predecessor](README.md) only in the three table values above.
All heap measurements and Drop checks agree. The flat-tail fallback still
costs 6,424 more bytes than the general emitter control. The original
64 MiB owning application gate remains open.

The [successor receipt](successor.json) binds the production
[patch](successor.patch), its full source before and after the edit, all 13
scoped source outputs, the two regenerated diagnostic tables and the six
selector logs. The candidate archives only the [three changed or new logs](successor-logs/).
The existing [predecessor logs](logs/) also supply the three identical logs.

## Reproduce

Use the clean pinned checkout, dependencies, and commands in
[the predecessor packet](README.md) to reproduce its five exact selectors.
For the candidate, set `source` to that same clean checkout and `debug`
to its existing validated dependency directory on the SSD.

```sh
successor=$(mktemp -d '/Volumes/Extreme SSD/Semaprax/.maintenance/tmp/opt892-successor.XXXXXX')
python3 -B "$packet/prepare.py" "$source" "$successor/scoped" "$debug"
python3 -B "$packet/stage-successor.py" "$successor/scoped" "$source"
python3 -B "$packet/compile.py" "$successor/scoped"
python3 -B "$packet/run.py" "$successor/scoped" "$packet/successor.json"
```

Staging checks the hashes in both receipts, applies the patch to the owned
scratch checkout to generate the diagnostic tables, and restores the
checkout before the source inverse runs. The five existing selector bodies
are intact. The flat-tail selector copies the existing physical-cut
fixture with three repeated suffixes and a final flat tail.
