# Diagnose a JSON document

Use the experimental v5 generator to find several failures in a response
without sending its values back to the caller. It accepts the same bounded
schema vocabulary as [v4](ANNOTATIONS.md). The validator runs in SEMAPRAX.
A separate host renderer maps byte locations to [JSON Pointers](https://www.rfc-editor.org/rfc/rfc6901)
and attaches messages.

Use the [native batch command](BATCH.md) for several documents or to
reuse a validator interactively. It accepts raw bytes via base64.

## Check a document

Set `SPX` to an absolute path to the trusted compiler. Use a private
absolute scratch directory. From the repository root, try the following
intentionally invalid document.

```sh
D=scripts/json_schema
work=$(mktemp -d "$TMPDIR/diagnostics.XXXXXX")
printf '%s' '{"type":"array","items":{"type":"integer"}}' > "$work/schema.json"
printf '%s' '[false,null]' | python3 -I -B "$D/validate_document.py" \
    --compiler "$SPX" --scratch "$work" --schema "$work/schema.json"
```

Both errors refer to `/items/type` in the schema. They refer to `/0`
and `/1` in the document, starting at byte offsets 1 and 7. Offsets
count bytes from zero in the **original** UTF-8 input. Paths can reveal
member names, including sensitive names. The output omits the failing values.

The command returns 0 for an accepted document, 1 for a reported failure
and 2 for an operational error or schema refusal. It reads at most 4,097
bytes and refuses input over 4,096 bytes before generation. It writes the
document as numeric byte literals to a temporary project and removes the
project on normal return. Use this wrapper for inspection. It runs the
interpreter separately for each requested result and can be slow for many
failures. A compiler failure, timeout, fuel exhaustion or helper drift
stops the command without publishing a partial response.

## Generate once for a fixed schema

Use `generate.py --diagnostics` with the [v3 project layout](STRUCTURAL.md).
The module exports two pure functions.

- `schema.generated.validate(input)` returns the first v4-compatible code.
- `schema.generated.diagnose(input, index)` takes an `i64` index from
  0 through 64. It returns -1 for other indices and 0 at or beyond the
  end of the failure list. Code 1 denotes invalid JSON and code 2 an
  input limit. Both are terminal and have no byte location. Every schema
  failure is encoded as `4096 * code + byte_offset`. Divide by 4,096 to
  obtain the code. The remainder is the token offset.

Query from zero until the first zero or the 65th failure. The first 64
failures are displayable. A positive result at index 64 sets `truncated`.
Exactly 64 failures followed by zero is complete. A caller that needs
only a verdict can use `validate` directly.

### Which failures appear

Rules traverse members in document order and elements in index order.
The generator preserves declaration order within schema arrays and sorts
schema mapping keys. It checks a member name, its named rule, every
matching pattern and any applicable fallback. A name failure points to
the opening key quote. Value failures point to the value token. Missing
members, dependency requirements, lengths, uniqueness and match counts
point to the containing instance. An absent key has no token of its own.

A type-tag mismatch can coexist with a failed `const` or group. Type-specific
checks apply only to the actual instance kind. References run before their
siblings. All failing `allOf` children contribute. An unsuccessful
`anyOf`, `oneOf` or `not` reports the group rule. Predicate evaluation
always starts with an independent validity check, including `contains`
and `if`. Only the selected conditional branch can emit child failures.
A failed local check suppresses the node's unevaluated fallback to avoid
cascading errors. Inner failures in different objects can still appear.
The list describes independent checks under these rules, without an
exhaustive tree of failed speculative branches.

Internally a nonpositive state carries the remaining number of failures
to skip. When it reaches zero the next failure returns a positive packed
word. This permits pure queries with no mutable cross-call state. V5
emits distinct helpers per occurrence to preserve locations instead of
using the older code-interval rebasing optimization. A large schema may
therefore hit the generated source limit sooner.

## Send and replay a compact packet

```sh
set -- -I -B "$D/generate.py" --compiler "$SPX" --scratch "$work" --diagnostics
python3 "$@" --table < "$work/schema.json" > "$work/table.json"
python3 "$@" < "$work/schema.json" > "$work/report.json"
pin=$(python3 -c 'import json,sys; print(json.load(sys.stdin)["binding"])' < "$work/report.json")
printf '%s' '[false,null]' > "$work/input.json"
python3 -I -B "$D/validate_document.py" --compiler "$SPX" --scratch "$work" \
    --schema "$work/schema.json" --packet < "$work/input.json" > "$work/packet.json" || test "$?" -eq 1
python3 -I -B "$D/diagnostics.py" --table "$work/table.json" --binding "$pin" \
    --document "$work/input.json" < "$work/packet.json"
```

The `spx.schema.5` table reconstructs the `semaprax.schema.v5` report.
Keep its trusted binding separately. The [single packet](diagnostics.py)
is a canonical JSON array containing `spx.diagnostics.1`, the binding,
the document digest, a truncation flag and the ordered words without
the zero terminator. The [batch API](diagnostic_batch.py) groups 1–32
documents using `spx.diagnostics.batch.1`, the binding, an ordered input
digest and an array of flag/word-list pairs. Its digest covers the ASCII
wire identifier, a zero byte and each document prefixed by its four-byte
big-endian byte length. Batch expansion returns one JSON line per document.

For 1–64 documents with different schemas use `mixed_packet(inputs, results)`
and `expand_mixed(raw, inputs)`. Each input is a tuple of report, separately
pinned binding and original bytes. Each result is one list of words including
the end marker or overflow word. The `spx.diagnostics.mixed.1` wire carries
one digest for the entire ordered request and the same flag/word-list pairs.
Its digest starts with the ASCII wire name and a zero byte, then includes
each fixed-width ASCII binding, four-byte big-endian document length and
document bytes. Document order and the schema assigned to each position
therefore matter. A consumer must already possess the original request
and trusted tables.

Rendering requires exact inputs and validates locations and representation.
Neither packet proves execution or prevents an author from fabricating
plausible results. Use the live validator for a decision. Expanded output
is bounded to 1 MiB. The [comparison](../../docs/AILANG-TWENTY-SEVENTH-REVIEW.md)
records the measurements and reproduction commands.
