# Group validation results from separate runs

Use [grouped.py](grouped.py) when several [sparse packets](RESPONSES.md)
share one generation binding. The validator can run in small batches to
fit its execution budget. The sender then transmits the binding and each
observed code's rule and path once. The receiver recovers the original
packets byte for byte, including batch order and sizes.

The [local structural replay](local-structural.json) executed five groups
of eight equality cases. Each used the same array validator and reported
the same `uniqueItems` pointer for duplicate elements. The [measurement
driver](verify_structural.py) checks the reports agree and reconstructs
each response with and without the full table.

| Transfer for 40 results | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Five independent sparse messages | 645 | 355 | 350 |
| One grouped message | 200 | 136 | 135 |

These totals count every message including its binding, codes, entries
and final LF. They exclude the optional full table, which the sender
and receiver can each retain locally. A receiver obtaining that table
specifically for verification must also account for its transfer.
Grouping leaves the five validator invocations and their costs unchanged.

## Usage

Set `binding` to the trusted binding from generation. Set `PACKETS` to
a file containing one canonical sparse packet per line, `TABLE` to the
corresponding packed table and `SCRATCH` to a private directory. Run from
the repository root and check each exit status before using the output.

```sh
D=scripts/json_schema
python3 -B -I "$D/grouped.py" join "$binding" < "$PACKETS" > "$SCRATCH/group.json"
python3 -B -I "$D/grouped.py" split "$binding" < "$SCRATCH/group.json" > "$SCRATCH/recovered.jsonl"
cmp "$PACKETS" "$SCRATCH/recovered.jsonl"
cat "$SCRATCH/group.json" "$TABLE" | python3 -B -I "$D/grouped.py" split "$binding" --verify > "$SCRATCH/verified.jsonl"
cmp "$PACKETS" "$SCRATCH/verified.jsonl"
```

Either command accepts `--verify` with the packed table appended as the
last stdin line. In Python, call `join(packets, binding, report=None)`
with a list of sparse byte strings or `split(raw, binding, report=None)`
with one grouped byte string. Supply the complete generation report
to verify every mapping against its bound table.

Both operations check canonical bytes, bounds and the expected binding.
Join refuses two different entries for one code. Without the full report
a consistent but false mapping can still pass. Table verification checks
the supplied mappings. Only the validation runs can establish that the
reported codes, order and batch sizes match the original inputs.

## Format and limits

The wire is one canonical ASCII JSON array followed by LF. Its elements
are `"spx.groups.1"`, the complete binding, an array of nonempty code
arrays in input order and the sparse entries for the union of observed
codes. Codes 0–2 retain their [standard meanings](table.py). For each
other distinct code in ascending numeric order, encode its rule and
pointer using the existing sparse convention. On split, each batch
receives exactly the entries its codes require.

A transfer carries 1–256 codes in total, so its combined mapping fits
the same validation rules as one sparse response. Both the grouped
message and the concatenated original packets must fit in 1 MiB each.
The decoder enforces the reconstructed byte limit even when many
batches repeat a single long pointer. An optional packed table has its
own 1 MiB limit. Refusals emit no partial batch.

Run the [offline tests](test_grouped.py) from the repository root.

```sh
python3 -B -I -m unittest discover -s scripts/json_schema -p test_grouped.py -v
```
