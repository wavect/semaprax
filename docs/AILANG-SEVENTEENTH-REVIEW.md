# AILANG XVII | Checked repairs and integer readers

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

AILANG [v1.2.0](https://github.com/sunholo-data/ailang/releases/tag/v1.2.0) changes two findings from
earlier reviews. It can repair thousands of repeated comment markers in
one invocation. It also ships four little-endian bulk integer readers.
The [v1.1.0 results](../benchmarks/cross-language-v1/ailang/repairs/README.md#repeated-whole-line-comments)
remain useful for that binary only. This study uses the macOS arm64 release,
its [tagged source](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d) and isolated scratch files.
The target here is Sunholo's AILANG.

## How to decide whether to offer a repair

The AILANG [CLI](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/cmd/ailang/check_fix.go)
uses a [shared quick-fix engine](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/quickfix/quickfix.go)
and bounds convergence at 128 passes. A pass can fix more than one line.
Its [scanner](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/quickfix/hash_comment.go)
skips strings, character literals, existing comments and `#[` arrays. Once
a line is classified as a comment, an apostrophe in it cannot change the
interpretation of subsequent lines. The important improvement is batching
work at the lexical level, independent of the diagnostic count.

[The new trial](../benchmarks/cross-language-v1/ailang/repairs/README.md#release-120)
rechecks every resulting file. With two bad markers and a boolean where
an integer is required, the released fixer rewrote both markers and left
the type error on disk. A second example is more consequential. When a
module imported and called `decodeI32LE`, the checker suggested
`decodeF32LE`. The fixer changed the import, left the integer call intact
and exited 1. A fresh check also failed. Even a consistent rename would
change interpretation of the bytes. See the [captured diagnostics](../benchmarks/cross-language-v1/ailang/integers/local.json).

SEMAPRAX handles the three decisions separately.

1. For a known whole-line marker error, [the compiler](CANONICAL-COMMENTS-V1.md#whole-line-marker-runs)
   proposes one candidate for the entire buffer, re-lexes it and checks it.
   If a string contains a matching line or an unrelated error survives,
   no partial plan escapes. The compiler never guesses a different reader.
2. A [local client](../scripts/check_edits/README.md#whole-line-marker-preview)
   reconstructs the candidate, verifies the digests, asks the compiler to
   regenerate it and checks it again. Keep the candidate local when the
   agent only needs a count. Ask for the text to review it.
3. [Editor clients](../scripts/editor_lsp/README.md#whole-document-repairs)
   can request `source.fixAll.semaprax` for one synchronized standalone
   document. A client must negotiate versioned changes and explicitly opt
   in. The server checks its publication and a second preview. It returns
   one versioned edit. Existing document quick fixes and the general
   12-round, 128-edit policy retain their bounds. Large marker plans use
   the separate stdin route.

## How much information needs to travel

Both tools handled every clean case through 16,384 numbered markers.
The table counts complete stdout in `o200k_base` tokens. All successful
AILANG responses were 81 bytes and 30 tokens **after writing**. The first
two SEMAPRAX columns are actionable plans. The last two columns show
different ways to consume the result.

| Markers | General edits | Marker runs | Full preview | Local status |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 141 | 136 | 142 | 9 |
| 12 | 271 | 140 | 195 | 9 |
| 128 | 1,720 | 148 | 776 | 9 |
| 129 | refused | 154 | 787 | 9 |
| 1,024 | — | 161 | 5,285 | 10 |
| 4,096 | — | 165 | 23,720 | 10 |
| 4,097 | — | 164 | 23,725 | 10 |
| 16,384 | — | 169 | 97,444 | 10 |

At 128 markers the checked plan costs 91.4% fewer tokens than general
edits on the same input. On `cl100k_base` it takes 144 versus 1,716.
We stopped requesting general edits after the first refusal. At 16,384
markers five runs describe the changes in 422 bytes. Repeated line widths
explain the compression. Irregular offsets can require one run per pair.
A separate regression fits 18,000 irregular edits exactly at 256 KiB and
refuses one extra byte. The local status covers only the final message
to an agent. The host still processes the plan, text preview and fresh
diagnostics. See [both encodings and response hashes](../benchmarks/cross-language-v1/ailang/repairs/markers.json).

## From binary format to checked program

The [design](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/design_docs/planned/v1_2_0/m-binary-integer-readers.md)
lists 24 reader names across scalar, packed and strided layouts.
[Import probes](../benchmarks/cross-language-v1/ailang/integers/README.md)
found four callable functions under those names. The released
[array module](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/std/array.ail#L182-L206) and
[VM adapters](https://github.com/sunholo-data/ailang/blob/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d/internal/vm/builtins_array_codec_test.go#L12-L40)
agree. For signed i64 and unsigned u32, packed and strided little-endian
formats, all 28 test modules matched a Python oracle in ordinary,
bytecode and strict bytecode modes. Ten returned success values and
18 returned errors in each mode. All 84 processes exited zero. Testing
only exit codes would have hidden the entire failure distinction.

| Question | SEMAPRAX route | What the check establishes |
| --- | --- | --- |
| Read one word or an overlapping window | [Standard byte views](../std/bytes/README.md) | Borrowed scalar and indexed strided access to u16, u32, i32 and i64 in either byte order. |
| Decode a whole packed field or one field per record | [Integer columns](../examples/integer-columns/README.md) | An importable project with two parameterized operations covers 16 layouts and owns its result. |
| Can the caller pass a malformed layout? | [Preflight predicates](../examples/integer-columns/src/columns.spx) | Validate width, sign, count, division and the final reachable field before allocating. Bulk decoding requires disjoint rows. |
| Do implementations agree? | [Independent verifier](../examples/integer-columns/verify.py) | Compare values on the interpreter, native C and a private Core Wasm fixture. Test invalid calls separately. |

The standard byte profile exposes borrowed views. The owned result uses
`owned-data-api.v1` in a reusable project, with a vector ceiling of 8,192
elements. The ceiling tests exercise admission. They do not measure a
full-size decode. Rejecting invalid calls by precondition differs from
returning an AILANG `Err`. Validate untrusted layouts first. The comparison
covers behavior on the named fixtures, with no speed or universal
machine-code correctness claim.

## What upstream reports changed about the experiment

- [VM contract checks](https://github.com/sunholo-data/ailang/issues/2616) and
  [map key handling](https://github.com/sunholo-data/ailang/issues/2376) describe cases where checking and
  running can have different outcomes. We recorded successful checks,
  actual values and refusals separately, including strict bytecode.
- [Reserved invariant syntax](https://github.com/sunholo-data/ailang/issues/2298) and
  [CLI coverage](https://github.com/sunholo-data/ailang/issues/2146) motivated testing the callable surface
  independently of the plan. These reports are leads. We did not reproduce
  the unrelated issues or infer their status from a title.
- The [Windows timing triage](https://github.com/sunholo-data/ailang/pull/2858) and
  [controller changes](https://github.com/sunholo-data/ailang/pull/2857) concern host measurements and
  automation. Neither establishes language performance. We report the host
  and count complete serialized responses without extrapolating latency.

## Branch work

- [#2334](https://github.com/wavect/semaprax/issues/2334) Read signed 32-bit words in either byte order from checked views
- [#2335](https://github.com/wavect/semaprax/issues/2335) Complete strided reads for u16 and i32
- [#2336](https://github.com/wavect/semaprax/issues/2336) Negotiate explicit SEMAPRAX source.fixAll actions
- [#2337](https://github.com/wavect/semaprax/issues/2337) Refresh repeated repair results against AILANG v1.2.0
- [#2338](https://github.com/wavect/semaprax/issues/2338) Decode packed integer columns into a bounded owned result
- [#2339](https://github.com/wavect/semaprax/issues/2339) Construct one checked document-wide action for eligible mistakes
- [#2340](https://github.com/wavect/semaprax/issues/2340) Audit release 1.2 integer decoding through the actual AILANG executable
- [#2341](https://github.com/wavect/semaprax/issues/2341) Compare checked compact repair costs and actual replay
- [#2342](https://github.com/wavect/semaprax/issues/2342) Add a bounded large comment repair route without widening default suggestions
- [#2343](https://github.com/wavect/semaprax/issues/2343) Decode interleaved integer columns with strict validation
- [#2344](https://github.com/wavect/semaprax/issues/2344) Bind fix-all actions to authority and current diagnostics
- [#2345](https://github.com/wavect/semaprax/issues/2345) Check AILANG packed and strided results on available execution engines
- [#2346](https://github.com/wavect/semaprax/issues/2346) Publish a current release and implementation review for AILANG
- [#2347](https://github.com/wavect/semaprax/issues/2347) Compress repeated marker replacements into checked byte runs
- [#2348](https://github.com/wavect/semaprax/issues/2348) Exercise binary readers across interpreter, native and Wasm routes
- [#2349](https://github.com/wavect/semaprax/issues/2349) Exercise opt-in fix-all over a real editor session
- [#2350](https://github.com/wavect/semaprax/issues/2350) Publish replayable AILANG integer observations with cost accounting
- [#2351](https://github.com/wavect/semaprax/issues/2351) Replay large marker repairs against both digests before showing source
- [#2352](https://github.com/wavect/semaprax/issues/2352) Test repair shape, Unicode, budget and policy boundaries
- [#2353](https://github.com/wavect/semaprax/issues/2353) Protect integer imports from type-changing repair suggestions
- [#2354](https://github.com/wavect/semaprax/issues/2354) Keep marker preview validation local and emit a small status for agents
- [#2355](https://github.com/wavect/semaprax/issues/2355) Allow checked marker runs through the editor byte limit
