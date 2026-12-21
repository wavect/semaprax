# Send one batch of validation results

Use [responses.py](responses.py) when the recipient needs ordinary
`code`, `rule` and `path` JSONL but does not cache the validator's error
table. Each response carries one complete generation binding, the
ordered result codes and only the rows needed to explain them.
The [generator](README.md) and its default output are unchanged.

## CLI

Keep the trusted `binding` from the exact generation report and its
corresponding `--table` output. Set `TABLE` to that packed table file and
`SCRATCH` to a private directory. The sender passes the validator's
decimal results on the command line. This example sends four results,
including two successes.

```sh
D=scripts/json_schema
python3 -B -I "$D/responses.py" sparse "$binding" 0 1 0 2 < "$TABLE" > "$SCRATCH/batch.json"
python3 -B -I "$D/responses.py" expand "$binding" < "$SCRATCH/batch.json" > "$SCRATCH/display.jsonl"
cat "$SCRATCH/batch.json" "$TABLE" | python3 -B -I "$D/responses.py" verify "$binding" > "$SCRATCH/verified.jsonl"
cmp "$SCRATCH/display.jsonl" "$SCRATCH/verified.jsonl"
```

Check each exit status before using an output. A refused batch produces
no stdout. The sender and the optional `verify` operation validate the
complete packed table against the trusted binding. The last two commands
are useful when the receiver also has a copy of that table.

**Trust boundary.** Obtain the expected binding independently of the
packet. The `expand` command checks structure, canonical bytes and binding
equality. An attacker can copy the binding into a packet containing a
different, well-formed pointer. Use the resulting text for display only.
The `verify` command regenerates the entire packet from its code sequence
and the supplied table and requires an exact byte match. This checks the
mapping for every supplied code. Only a trusted validation run can establish
which inputs produced those codes or whether any results were omitted.

## Wire format

A packet is one canonical ASCII JSON array followed by LF. The four
positions are the literal `"spx.responses.1"`, a lowercase
`sha256:` binding with 64 hex digits, an array of 1–256 result codes
and an array of entries. Codes are integers from 0 to 99,999. Preserve
their order and multiplicity. The three standard results use the
[shared definitions](table.py) for success, document failure and input
limit. They require no entries.

For each distinct remaining code in ascending numeric order, include a
single entry. A JSON Pointer alone encodes a rule identical to its last
literal component. Otherwise send `[rule, path]`, including cases such as
`["integer","/type"]`, `["required","/required/0"]` and `["false",""]`.
Escaped pointer components remain unchanged. The decoder rejects extra or
missing entries, redundant rule names, invalid pointer escapes, unpaired
surrogates and noncanonical JSON. Rule names use 1–64 ASCII letters or
digits and begin with a letter. Each encoded pointer including quotes and
LF is limited to 16 KiB. Each packed table or packet is limited to 1 MiB.

In Python, call `sparse(report, codes)` with a generation report and list
of integer codes. Call `expand(raw, binding)` to decode a packet or
`expand(raw, binding, report)` to check its mapping against a complete
report. Both return the same bytes as concatenating individual
`generate.explain` results serialized with `table.encode`.

## Measurement and tests

The [extended replay](verify_extended.py) measures the entire packet
including the binding and entries, then checks both decoding modes
against ordinary expanded JSONL. It counts bytes and tokens separately
for the packet, full packed table, compact code stream and expanded
stream. A first batch using the full table pays for the table and
code stream together. A sparse batch pays for its own packet each time.
For a receiver fetching the full table expressly to verify a packet,
add that table's cost too. The standalone display route needs no table
transfer. Savings depend on the batch's code and pointer distribution.

In the [local capture](local-extended.json), the synthetic
[scale workload](scale.py) sent 12 results with nine distinct nonstandard
codes from 430 rows. The comparison counts setup and response as separate
messages. All routes assume the receiver already has the trusted binding.

| First batch | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Expanded JSONL | 718 | 208 | 197 |
| Sparse packet | 467 | 163 | 160 |
| Full table plus compact codes | 21,556 | 5,695 | 5,547 |
| Full table plus sparse packet for verification | 21,988 | 5,834 | 5,683 |

The sparse packet saved 45 o200k_base tokens on that first batch. On
the four-result letters workload it cost 65 tokens against 58 for expanded
JSONL. With a trusted table already cached, the 12 scale codes alone cost
24 tokens in each vocabulary.

Run the [offline tests](test_responses.py) from the repository root.

```sh
python3 -B -I -m unittest discover -s scripts/json_schema -p test_responses.py -v
```
