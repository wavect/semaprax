# Near-duplicate fingerprints

Partial alloc-tier package `std.simhash`, written in SEMAPRAX. It computes a
64-bit SimHash so that an ingest pipeline can pick out likely repeats before an
optional embedding step. It has no effects and calls no model or network.

The comparison is approximate. A small distance, even zero, does not establish
equality, identity or authority: word order is ignored and hashes can collide.
Use it to group records for review, never to delete, merge or authorize. Token
hashes are not cryptographic and a hostile author can steer them.

Use it from an `owned-data-api.v1` project with `std.simhash = "^0.1.0"` in
`[dependencies]`.

- `compute(data)` takes `borrow Slice<u8>`, normally `str_as_bytes(text)`, and
  returns a `Fingerprint` with `scheme`, `status`, `tokens` and `bits`.
- `distance(left, right)` is the Hamming distance of two `bits` values, 0 to 64.
  The sign bit counts like any other.
- `comparable(a, b)` is true when both are ready and share a scheme.
- `likely_repeat(a, b, threshold)` is true when they are comparable and at most
  `threshold` bits apart. The threshold must be in 0..64.
- `scheme_version()` is 1. Store it with saved bits. Any change to the rules
  below needs a new number.

[examples.spx](src/examples.spx) groups four records and keeps all of them.

## Scheme 1

| Rule | Definition |
| --- | --- |
| Token | Longest run of ASCII letters, ASCII digits and bytes 128 to 255 |
| Separator | Every other ASCII byte, including `_`, `-` and NUL |
| Case | ASCII letters fold to lower case; nothing else folds |
| Unicode | UTF-8 bytes as supplied, without normalization, validation or word segmentation |
| Hash | FNV-1a 64, then `h ^= h >> 32; h *= p; h ^= h >> 29; h *= p; h ^= h >> 32` with the FNV prime `p`, modulo 2^64 |
| Weight | One for each occurrence of a token |
| Bit | Set when more than half of the tokens have it set; a tie leaves it clear |

`status` is 0 when ready, 1 when there are no tokens, 2 above 32,768 bytes and
3 above 4,096 tokens. The byte limit is checked first. Statuses 1 to 3 carry
zero `bits` and `tokens` and are never likely repeats, even of themselves.
Over-limit input is refused, not truncated; split it in the caller.

Consequences to expect:

- Composed and decomposed forms of one letter differ, as do `É` and `é`.
- Unicode spaces and punctuation stay inside tokens. Text without ASCII
  separators, such as Chinese or Japanese, becomes very few tokens, so edits
  to it are usually missed.
- Short documents have few votes per bit: one changed word can move many bits.
- Reordered text is always a match, including when the order changes the meaning.

## Measurement

The Rust test `simhash_labeled_corpus_reports_errors_and_cost` uses 12 labeled
pairs: six repeats and six distinct pairs, including a reordered sentence with
another meaning and a repeat with most words replaced. An independent Rust
implementation computes the expected values, which the interpreter, native C11
and Core Wasm must reproduce. The test prints true matches, false positives and
misses at thresholds 3, 6, 10 and 16, the interpreter steps and the native time
for a document at both limits. Run it with:

```sh
cargo test --locked -p semaprax --test project standard_library::simhash -- --nocapture
```

Local macOS arm64 results for the scheme 1 fixtures in this revision follow.
The interpreter, native C11 at `-O0` and `-O2`, and Core Wasm agreed with
the independent Rust implementation.

| Maximum distance | Repeats found | False positives | Misses | Distinct pairs rejected |
| --- | ---: | ---: | ---: | ---: |
| 3 | 2 | 1 | 4 | 5 |
| 6 | 5 | 1 | 1 | 5 |
| 10 | 5 | 1 | 1 | 5 |
| 16 | 5 | 1 | 1 | 5 |

The 24 fingerprints took 373,723 interpreter steps. One 32,768-byte input
with 4,096 tokens took 5,512,434 steps. A single native `-O2` process took
415.37 ms including startup to compute 200 fingerprints of that input.
Twelve pairs cannot establish an error rate for a deployment. The example
uses 10 for illustration. Review matches before taking action.

Time is linear in the input bytes and tokens, plus 64 steps of voting. Working
space is fixed: sixteen `i64` counter words, with no allocation by the library.
A `Fingerprint` has four `i64` fields. Comparing all pairs of `n` records needs
`n * (n - 1) / 2` comparisons; the package has no index.
On the interpreter, large documents need a higher `--max-steps`.

Targets are the interpreter, native C11 and Core Wasm.
