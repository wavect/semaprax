# Send initial source and edits together

Use this client when the receiver lacks the base. If the receiver can open the
exact base already, the [resident client](../check_edits/README.md) avoids
sending it. Both clients validate the same plan and invoke the same standalone
checker in a private scratch directory. Neither writes source or runs programs.

## Send and receive

Use absolute paths and [offline tokenizer setup](../../benchmarks/cross-language-v1/ailang/README.md#local-setup)
on the sender. Provide a compact UTF-8 JSON plan with a final LF. Its first
element is `sha256:` followed by the lowercase hex digest of the original bytes.
Each additional element is a list of replacements with half-open UTF-8 byte
offsets relative to the preceding round. The [resident limits and ordering](../check_edits/README.md)
apply. This example adds a trailing comment on a new line.

```sh
python3 -I -B - "$BASE" > "$SSD_TMP/plan" <<'PY'
import hashlib, json, pathlib, sys
data = pathlib.Path(sys.argv[1]).read_bytes()
end = len(data)
print(json.dumps(["sha256:" + hashlib.sha256(data).hexdigest(),
                  [[end, end, "\n// reviewed\n"]]], separators=(",", ":")))
PY
python3 -I -B scripts/source_lines/request.py --base "$BASE" --tokenizer o200k_base \
  < "$SSD_TMP/plan" > "$SSD_TMP/request"
python3 -I -B scripts/source_lines/check.py --compiler "$SPX" --scratch "$SSD_TMP" \
  < "$SSD_TMP/request"
```

The receiver only needs Python and a trusted local compiler. It accepts a
single plan line, then a one-byte mode and all remaining bytes as the payload.
Transfer bytes unchanged. The dictionary can contain ASCII control characters.
The caller supplies the executable and scratch paths separately. No path or
operation in the payload is interpreted as a host command.

The sender compares complete requests with the chosen tokenizer. In a tie it
prefers the earlier row. Framing is charged even if raw source wins.

| Mode | Payload | Bounds |
| --- | --- | --- |
| `R` | Original UTF-8 bytes | 256 KiB |
| `P` | `source-lines-v1` JSON with byte count, SHA-256 and literal or decimal-template rows | 6,100,000 packet bytes and 100,000 expansion items |
| `D` | `source-literals-v1` JSON header with byte count, SHA-256 and replacement pairs, LF, encoded body | 16 KiB header and 24 distinct single-byte keys |
| `S` | Fixed SEMAPRAX syntax table v1, enabled on the sender with `--syntax-v1` | 256 KiB for the payload and expanded source |

Use `--syntax-v1` only with a receiver that understands `S`. For example,

```sh
python3 -IB scripts/source_lines/request.py --base "$BASE" --tokenizer o200k_base \
  --syntax-v1 < "$SSD_TMP/plan" > "$SSD_TMP/request"
```

The receiver command is unchanged. Earlier receivers refuse `S`. Without
the flag the sender continues to choose among `R`, `P` and `D`. The new
candidate must cost strictly fewer tokens than the best of those three
to be selected. The [fixed table](syntax.py) replaces recurring byte
sequences without interpreting syntax, so the exact original spelling
of strings, whitespace and comments survives. It uses reserved control
bytes and needs a byte-preserving channel. The existing plan digest
binds the decoded base. Changing the table requires a new mode tag.

Line templates retain constant numbers such as `64` in `i64`. Changing
decimal positions share a start, signed step and count. The dynamic dictionary mines
up to eight consecutive chunks in the first 64 KiB. Keys are absent from the
original and cannot occur in replacements. Each substitution expands once.
The P and D codecs limit decoded source to 1,000,000 bytes. The checker applies its
stricter 256 KiB limit to the base and every candidate, and 8 MiB each to
the plan, cumulative source and compiler requests. Digests detect corruption
and stale bases. They do not authenticate the sender.

The receiver withholds output until every frame is present and the process
status agrees. Exit 0 means every check accepted, 1 means at least one source
was rejected and 2 means refusal. Add `--full` for complete source-bound
batch replies including revisions for verified sources. Brief replies require
the caller to preserve order. See [measurements](../../benchmarks/cross-language-v1/ailang/transfer/README.md).

## Choose an initial source handoff

When the recipient needs the original files and no edits are known yet,
[handoff.py](handoff.py) accepts an ordered JSON object of labels and source
strings on stdin. Use a trusted local compiler with the installed `text1`
codec, an existing private scratch directory and the same offline tokenizer
setup as above. Both paths must be absolute.

```sh
printf '%s' '{"app":"module demo;\n"}' |
  python3 -IB scripts/source_lines/handoff.py --compiler "$SPX" --scratch "$SSD_TMP" \
    --tokenizer o200k_base --task "Add a function returning 42." > "$SSD_TMP/handoff.json"
```

The sender writes one compact UTF-8 JSON array `[instruction,files]` without a
trailing newline. The raw instruction contains the task and a guide to the
ordered object. The packet instruction also supplies the complete codebook,
and its files are `["text1",{...}]`. Pass just that second element, serialized
as compact JSON, to `semaprax source-packet unpack` to recover the raw map.
Send the whole handoff to the recipient. This is a separate format from the
edit requests above.

- Choose `o200k_base` or `cl100k_base` with tiktoken 0.12.0. The lower token
  count for the entire array wins. Raw wins ties. No later messages count.
- Supply 1–8,192 UTF-8 bytes of task text and at most 65,536 bytes on stdin.
  Include at least one label matching `[A-Za-z_][A-Za-z_0-9]*`. All labels
  must match and be distinct after JSON decoding. Each source string may
  contain 0–8,192 UTF-8 bytes. Comments, line endings and incomplete source
  are preserved.
- If the tagged pack request or predicted packet exceeds 65,536 bytes,
  only raw is eligible. That limit applies to the codec, so the complete
  handoff including instructions can be larger. For eligible packets the
  sender checks all dictionary codes, exact packed bytes, the decoded map
  and compiler identity. Unexpected failures refuse the handoff with exit
  2 and empty stdout. The sender never runs source.

The [cold handoff replay](../../benchmarks/cross-language-v1/landscape/cold_handoff.py)
also counts a fixed later repair exchange. Its retrospective best route can
differ from the cheapest initial message.
