# AILANG XXXII | Read access, canonical bytes and replay

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: Language designers and benchmark maintainers.

On 21 December 2026 both tools read the expected byte, blocked a write
in read-only mode and created a file with write permission. Six shared
Base64url encodings agreed. Three of thirteen decoding probes exposed a
choice between accepting aliases and requiring canonical text.

The tests used the Darwin arm64 [AILANG v1.3.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.3.0)
at [5fade6d](https://github.com/sunholo-data/ailang/commit/5fade6d04ff42a0e2058635d2369507913cd11bf).
The [reviewed tree](https://github.com/sunholo-data/ailang/tree/9c6c8959b60d167857ad61da893caf8cb045e61e) had no intervening
changes under `cmd`, `internal` or `std`. We checked the binary and ran it
in a host sandbox with private scratch storage and network access denied.
Two runs of each paired driver produced byte-identical receipts using
the same binaries. These are local observations on fixed inputs.

## Filesystem authority · #2711 and #2712

The [earlier comparison](../benchmarks/cross-language-v1/ailang/fs_policy/README.md)
checked programs without executing them. That distinction matters after
[AILANG #2590](https://github.com/sunholo-data/ailang/issues/2590). AILANG still spells both effects
`FS`. Its [runtime mode](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/internal/effects/fs_mode.go) narrows the
grant with `FS[mode=read]` or `fs_read_only = true`. A program can pass
ordinary type checking and encounter a refusal on the executed path.

SEMAPRAX already separated read and write declarations. A caller that
owns a writable provider can now lend it to a single invocation through
[a read-only adapter](FILESYSTEM-IO-V1.md#read-only-provider-borrows).
The adapter checks logical components before dispatch. The provider
retains physical path resolution and settlement responsibilities.

| Probe | AILANG execution | SEMAPRAX declaration check | SEMAPRAX execution |
| --- | --- | --- | --- |
| Read `input` | Read A | Allowed | Read A |
| Create `result`, read-only | E_FS_READ_ONLY | Denied | Filesystem code 6 |
| Same create, writable | Wrote A | Denied | Wrote A |
| Read with extra SEMAPRAX write permit | Read A | Denied | Read A |
| Read `in/a` under `in` | Unpaired | Allowed | Read A |
| Read `input` under `in` | Unpaired | Allowed | Filesystem code 6 |
| Create with subtree borrow | Unpaired | Denied | Filesystem code 6 |

The [driver](../benchmarks/cross-language-v1/ailang/fs_policy/runtime.py)
runs the standalone read-only check independently from execution.
The positive control intentionally grants write access at execution.
AILANG has no separate unused write declaration in this read fixture.
All writes start with an absent destination. Overwrite behavior differs.
The [receipt](../benchmarks/cross-language-v1/ailang/fs_policy/runtime.json)
records publication and the source and tool digests.
[Provider tests](../tests/useful_data/filesystem_interpreter.rs) also check
callback counts, binary names, malformed paths, checked non-publication,
settlement and continued use of the original provider.

## Base64url · #2705 and #2706

AILANG's [byte library](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/std/bytes.ail#L39-L55) wraps
[Go's raw URL decoder](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/internal/builtins/bytes.go#L304-L312).
For identifiers a caller may need a single spelling per byte sequence.
The [SEMAPRAX Project](../examples/base64url-project/README.md)
checks the alphabet, length and unused bits and returns an error offset.
The existing padded Base64 API keeps its own behavior.

| Input | AILANG decode then encode | SEMAPRAX |
| --- | --- | --- |
| `_x` | `_w` | Tail bits at byte 1 |
| `__9` | `__8` | Tail bits at byte 2 |
| `AA` then LF | `AA` | Alphabet at byte 2 |

The [paired receipt](../examples/base64url-project/paired.json) also
covers empty input, all 256 byte values together, impossible length,
padding, standard alphabet substitutions and non-ASCII input. Five
canonical strings succeeded and five malformed strings failed on both.
The [independent verifier](../examples/base64url-project/verify.mjs)
checks six short vectors on interpreter and native code, every one-byte
value on web Wasm, the maximum 768-byte payload and one byte over budget.
It verifies relocation, persistent identities and a type error. The hosted
owned-buffer helper preserves a suffix sentinel. The web adapter validates
before returning a byte array and copies bounded groups per call.
This is a bounded example library. AILANG offers built-in functions and
the broader sizes of its host library.

## Prepared session replay · #2709 and #2710

AILANG's [compile and validateCompiled](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/std/jsonschema.ail#L979-L1004)
let the caller reuse a schema. SEMAPRAX's prepared session already
amortized setup. A saved slot number alone could not tell an offline
reviewer which schema and exact document produced a diagnostic packet.

[Replay](../scripts/json_schema/SLOT-REPLAY.md) now checks the saved
setup, ready list and use confirmation against reconstructed bindings,
then decodes the retained frame using the live parser. It preserves lexical
differences such as `1.00` versus `1.0 `. A mismatch refuses the entire
packet. The v6 path starts no child process. The optional v7 path requires
the selected pinned pattern compiler. Neither starts the validation engine.
Replay establishes consistency with supplied evidence. A caller still
needs to trust the pins and obtain the transcript from a trusted source.

The [fixture generator](../scripts/json_schema/slot_replay_measure.py)
checks that both forms describe the same integer and string schemas
and documents. The measurement charges setup, ready and confirmation
once, plus 128 frames of two documents. It excludes result packets.
Counts use tiktoken 0.12.0 `encode_ordinary` on each LF-terminated message.

| Unit | Ordinary per frame | Handshake | Slot frame | Ordinary total | Prepared total | First cheaper frame |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Bytes | 148 | 386 | 33 | 18,944 | 4,610 | 4 |
| o200k_base | 65 | 197 | 16 | 8,320 | 2,245 | 5 |
| cl100k_base | 63 | 195 | 16 | 8,064 | 2,243 | 5 |

For one or two requests, send ordinary frames. At 128 requests the same
two documents cost 73.0% fewer o200k tokens with slots. These figures
compare SEMAPRAX wire formats only. The binding strings affect token counts.
The measured v6 engine pin was
`sha256:56eab094e07073e0b283c7622a7d1ff98d9aa6e1a7aa7852b8ea28b230cd86e9`.

## Editor coordinates · #2707 and #2708

[AILANG #2733](https://github.com/sunholo-data/ailang/issues/2733) and the
[terminal design notes](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/design_docs/planned/m-terminal-ui-loop-lab-hardening.md)
illustrate the cost of using a single width for different consumers.
For example, the emoji in `a😀b` occupies four UTF-8 bytes, two UTF-16
code units and one Unicode scalar. A terminal may give it two cells.
An editor must use the negotiated unit even if the glyph looks identical.

The [editor](../scripts/editor_lsp/README.md) honors the first supported
client encoding and defaults to UTF-16. UTF-32 uses scalar offsets on
the same sparse checkpoints. [Position tests](../scripts/editor_lsp/test_positions.py)
exercise CRLF, lone CR, combining marks, tabs and invalid boundaries.
Live tests cover edits, diagnostics, references and rename. Token tests
cover semantic token positions and lengths. This comparison concerns
coordinate design. No terminal rendering or AILANG LSP parity is inferred.

## Other upstream changes and evidence limits

The [release notes](https://github.com/sunholo-data/ailang/blob/9c6c8959b60d167857ad61da893caf8cb045e61e/changelogs/v0.32-current.md#L7-L20)
also cover a shared package-directory flag, root dependency overrides
and an early warning for [invalid key types](https://github.com/sunholo-data/ailang/issues/2376).
These address distinct problems. Resolver overrides would need provenance
through the selected dependency graph. A warning on known concrete types
alone leaves generic instantiations to be checked separately.

The open [platform split](https://github.com/sunholo-data/ailang/pull/2872) and
[bytecode coverage discussion](https://github.com/sunholo-data/ailang/pull/2873) highlight the value of
testing the installed path for each backend. The latter reports missing
ZIP and XML operations. Neither proposal is treated as released behavior.
This batch exercised the public web binding separately from the hosted
buffer helper, and the filesystem cases used checked interpretation.
It establishes no general backend speed advantage or end-to-end
[production compiler correctness](https://github.com/wavect/semaprax/issues/2528).
