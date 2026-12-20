# Checked entry expressions and batches

Status: Editor guide.

Audience: editor and language server developers.

Use `semaprax editor-buffer sketch` when creating one new standalone
program with a short entry expression. A separate editor or tool can
supply the command. The only program input comes from stdin.

```sh
semaprax editor-buffer sketch <<'END'
probe app
fn clip(x:i64,limit:i64)->i64{if x>limit{limit}else{x}}
return clip(27,21)
END
```

This produces [clip.spx](../benchmarks/cross-language-v1/thera/cases/clip.spx)
on stdout. The final `return` line is a request to create `fn main() -> i64`
with the supplied tail expression. It is editor input only. The canonical
program uses ordinary SEMAPRAX syntax.

## Admission

The [creation profile](EDITOR-CREATE-V1.md) applies with these refinements.

- Start with a module name and an unused stable ID prefix separated by
  one ASCII space, followed by LF. Add zero to 63 helper functions. Name
  each helper exactly once. An explicit `main` would duplicate the generated
  entry and is refused.
- The last line starts in column zero with `return ` and contains one
  nonempty, semicolon-free expression. It may have a final LF. Helpers
  and the expression must each have balanced delimiters. The expanded
  entry counts toward the 64-function and 64-level nesting limits.
- The compiler inserts the entry, validates the entire program, formats
  it and checks the exact canonical bytes and ordered identities again.
  Nothing executes. The operation reads no source path and writes no file.
  A project must check that its chosen identities are available.

## Batches

```sh
semaprax editor-buffer sketch-batch <<'END'
probe app
return 42
---
probe app
return 43
END
```

Separate independent members with a line containing exactly `---`,
using LF. Neither outer separators nor empty members are accepted.
The compiler treats the programs as separate alternatives. They can
reuse names and IDs across members, and cannot call one another.
Do not install them as a single module.

| Operation | Members | Successful stdout |
| --- | ---: | --- |
| `sketch` | 1 | Canonical UTF-8 module with final LF |
| `sketch-batch` | 1–16 | One length line followed immediately by that many bytes of canonical source for each member in input order |
| `sketch-check` | 1–16 | `ok N` and LF, where N is the number checked |

A length line consists of the shortest decimal byte count followed by
LF. Each count includes the module's final LF and excludes the length
line itself. There is no padding, count header or extra separator.
Consumers must check that exactly the expected frames were received.

The entire input is limited to 65,536 bytes including separators. The
staged output is limited to 1 MiB including any length lines. Check-only
mode enforces the batch limit even though it emits just the count.
It gives no source, identity, digest or execution receipt. Use
[create](EDITOR-CREATE-V1.md) for a caller-specified output budget
or a complete entry body.

Invalid arguments exit 2. Invalid UTF-8, excessive input, a rejected
member or an output failure exits 1. The first rejected member has a
one-based index on stderr. No source is sent before the entire request
passes. As with other stdout routes a disconnected writer can interrupt
delivery. Success exits 0.

[Tests](../tests/projections/editor_buffer/sketch.rs) cover canonical
bytes, frame order, entry injection, argument bounds, and failed first,
middle and last members. Run `cargo test --locked -p semaprax --test projections editor_buffer::sketch::`.

## Review a batch

`semaprax editor-buffer sketch-review <max-bytes> [--brief|--compact|--edits]` accepts
the same input as `sketch-check` and checks each member independently.
Use it to fix several drafts in one round trip. For example, the following
request leaves the first member intact and diagnoses the second.

```sh
semaprax editor-buffer sketch-review 4096 <<'END'
probe app
return 42
---
probe app
return missing()
END
```

Read stdout on exit 1 as well as exit 0. The default reply is a single
`semaprax.editor-buffer.v1` JSON object with operation `sketch-review`.
The `source_sha256` value is `sha256:` followed by the lowercase hex
digest of the entire request, including separators and the final LF if
present. Discard a reply if the current buffer has changed.

The `projection` object contains the count `members` and an ordered array
`failures` with one row per failed member. All rows carry a one-based
`member`. A compiler failure supplies the first error's `code`, `message`,
nullable `help` and `range`. A pair `[start,end]` indexes the original
stdin bytes from zero, excluding the end. The mapping accounts for the
generated entry function and inserted IDs. Empty spans, generated text
and spans crossing generated text give `null`. A profile or size refusal
supplies a `reason` instead. Recheck after each correction since later
errors within the same member may now be visible.

`--brief` prints one line per failure. Compiler rows use
`N@start..end CODE advice` with the range omitted when unavailable and
the message used when no help is available. Structural rows use `N reason`.
On success it prints `ok N` and LF. Brief output omits the digest.
Use it only while holding the submitted buffer.

Exit 0 means every member passed. Exit 1 with a report means at least
one failed. Invalid UTF-8, excessive input, more than 16 members or
insufficient reply space exit 1 with no report. The staged 1 MiB limit
still applies to successful canonical frames. The separate decimal
reply budget of 1–16,777,216 bytes includes the final LF. Invalid
arguments exit 2. A write failure exits 1 and can interrupt delivery.

The [review regressions](../tests/projections/editor_buffer/sketch_review.rs)
exercise both renderings, source coordinates, input limits and refusal.

## Compact JSON and proposed repairs

Use `--compact` to keep a source digest without repeating the envelope
and field names. Use `--edits` only when a client wants a proposal for a
specific class of mistake. Both flags retain the input, exit status and
reply bounds above. Each response is a single JSON array and LF.

| Mode | Array | Rows |
| --- | --- | --- |
| `--compact` | `["sr1",hex,count,rows]` | `[member,start,end,code,advice]` or `[member,reason]` |
| `--edits` | `["se1",hex,count,rows]` | `[member,start,end,newName]` |

The lowercase 64-character `hex` is SHA-256 over the **entire original
stdin**, including separators and the final LF if supplied. It omits
the `sha256:` prefix. The count includes valid members. Rows are in
input order with one-based member numbers. An accepted batch exits 0
with no rows. A failed batch still exits 1 when a complete proposal is
available. No stdout means there is no usable report.

In `sr1`, locations follow the default JSON contract. Both coordinates
are null when no exact mapping is available. Advice is the compiler's
help text or, if absent, its message. A structural refusal is the
shorter two-element row. Use the full form to retain both message and
help.

In `se1`, start and end cover **only the misspelled identifier** in a
direct call. Each replacement is a plain ASCII identifier naming a
declared helper in that member. The compiler considers a single local
`SPX-T203` spelling suggestion per rejected member. Any unsupported
failure, ambiguous or nonlocal target, oversized candidate, or remaining
error after rechecking the **entire** corrected batch suppresses the
whole proposal. For a refusal retry with `--compact` for advice.

Before applying a proposal, verify the digest against the current buffer,
validate the schema, count and disjoint half-open byte ranges, and inspect
the suggested targets. Apply replacements in reverse byte order and
recheck the result. A successfully checked name can still differ from the
author's intent. The command never writes, executes or publishes source.
[Regression cases](../tests/projections/editor_buffer/sketch_edits.rs)
cover nested and length-changing edits, drift, ties and failed rechecks.

## Keep a batch open

Use `semaprax editor-buffer sketch-session <max-bytes>` on a private,
single-writer pipe to inspect a proposed repair before accepting it.
Only this process holds the batch. The operation has no source path,
execution or publication authority. Closing stdin discards its state.

Send a decimal byte length and LF, then exactly that many raw UTF-8 bytes.
The initial batch has the same 64 KiB input, 16 member, 1 MiB canonical
output and validation limits as `sketch-review --edits`. The first
reply is that operation's complete `se1` array with LF. Generation zero
holds the **original** bytes, even when the reply contains proposed edits.
An empty list means the submitted batch passed. A rejected member without
a verified repair terminates opening with exit 1 and no stdout.

For example, this opens a valid draft, replaces the last digit, and reads
the resulting generation. The original source has no final LF.

```sh
draft='probe app
return 41'
printf '%s\n%sedit 0 18 19 1\n2read 1\n' "${#draft}" "$draft" |
  semaprax editor-buffer sketch-session 4096
```

Commands have ASCII headers of up to 128 bytes including LF. Use decimal
unsigned integers, with a single space between fields. A body follows
its header directly and needs no separator before the next request.
Allow up to 64 commands after opening. Wait for the flushed reply to
each command before sending the next one.

| Header before LF | Meaning |
| --- | --- |
| `accept 0 HEX` | Apply every pending edit after checking generation and the exact opening digest. |
| `edit G START END SIZE` | Replace `[START,END)` in generation G with SIZE raw bytes after LF. Insert when START equals END. Delete with SIZE zero. |
| `read G` | Request the current raw batch. The reply is its byte length, LF and exactly those bytes. |
| `patch G COUNT` | Submit COUNT replacement frames as one change in generation G. |
| `stats G` | Report the validation work for the current generation. |

Every edit uses byte offsets in the current **sketch** batch, including
the separators. Both endpoints must be UTF-8 boundaries. Each successful
mutation validates the entire candidate batch, advances the generation
by one and clears any opening proposal. The response is `ok G COUNT`
and LF with the new generation and member count. No previous generation
can be read or reused. A checked repair still needs review for intent.

| Refusal before LF | Meaning |
| --- | --- |
| `stale` | Wrong generation or mismatched pending digest |
| `none` | No opening proposal remains |
| `range` | Reversed or out-of-bounds endpoints, or resulting input over 64 KiB |
| `invalid N` | Candidate failed validation at one-based member N |
| `limit` | Reply too large |

These refusals retain all current state. A stale edit still consumes
its body. The reply budget of 1–16,777,216 bytes includes framing,
applies separately to every response and must fit the opening proposal.
Invalid options exit 2. Invalid framing, a body over 64 KiB, invalid UTF-8,
truncated input, an extra command or I/O failure terminates with exit 1.
Earlier flushed replies remain visible. EOF between commands exits 0.
The process exit alone says nothing about whether a proposal was accepted.

The [protocol tests](../tests/projections/editor_buffer/session.rs)
cover replay, refusal and byte limits. The [live comparison](THERA-SESSION-REVIEW.md)
waits for each reply and checks the final bytes after a late failure.

## Atomic patches and incremental checking

Use `patch G COUNT` and LF followed by 1–64 replacement frames.
Each frame is `START END SIZE`, LF and exactly SIZE raw bytes.
All ranges refer to the same original generation G. Sort them by
strictly increasing start byte. Adjacent ranges are allowed. Overlap,
duplicate starts and invalid endpoints return `range`. The client
must still supply the entire framed request when stale or out of range.
An invalid frame, a count outside the bound or more than 64 KiB of
combined replacement bodies terminates the session. A patch counts as
one command. Only the complete candidate can advance the generation.

```sh
draft='a app
return 10
---
b app
return 20'
printf '%s\n%spatch 0 2\n13 15 3\n11133 35 1\n7stats 1\nread 1\n' "${#draft}" "$draft" |
  semaprax editor-buffer sketch-session 4096 --incremental
```

The example changes the results to 111 and 7. The first replacement
grows by a byte. The second range still starts at byte 33 of the
original input. Each body's length determines where the next header begins.

By default every mutation checks all members afresh. With
`--incremental`, the checker splits the new batch first. It can reuse
a previously successful member's canonical framed byte cost when
**all input bytes** of that member match, even if its position changed.
The independent sketch grammar excludes imports and shared declarations.
There is no cross-process cache. Only the current generation can supply
a hit. A changed separator can change which members qualify. The checker
reapplies the member count and combined canonical output bounds on every
candidate, including duplicate hits.

`stats G` returns `checked N reused M` and LF. The numbers cover only
the most recent accepted generation's member validation. Generation zero
counts opening inspections, including failed members. Separate work to
verify proposals is excluded. Failed requests preserve the prior counts
and cannot populate the cache. See the [differential regressions](../tests/projections/editor_buffer/incremental.rs)
and [measured edit sequence](THERA-INCREMENTAL-REVIEW.md).
