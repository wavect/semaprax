# Streaming release verifier

Audience: release maintainers and compiler contributors.

The native command passed three project tests, the synthetic checks below
and both published macOS arm64 archives on an M3 Pro with compiler `09c740b724`.
The driver accepts repeated groups of archive, digest and size options.
Each group starts a fresh process. Times include launch and polling for exit.
Peak RSS is for that process alone via wait4. These are individual local runs.

| Archive | Bytes | Time | MiB/s | Peak RSS |
| --- | ---: | ---: | ---: | ---: |
| [v0.15.0](https://github.com/wavect/semaprax/releases/tag/v0.15.0) | 43,930,045 | 0.921 s | 45.5 | 1,720,320 bytes |
| [v0.14.0](https://github.com/wavect/semaprax/releases/tag/v0.14.0) | 37,928,158 | 0.792 s | 45.7 | 1,720,320 bytes |

Both digests matched their release asset metadata and published SHA256SUMS.
This check does not establish who signed an archive.

The [release inspector](../README.md) reads a whole archive and stops at 16 MiB.
This Project is intended to check the size and SHA-256 of a streamed archive
through one reused 4096-byte buffer. It does not replace the inspector's other
checks.

## Use

```sh
cd examples/release-inspector/stream
semaprax build --manifest-path semaprax.toml --target native --output "$SSD_TMP/release-stream-verifier"

# Compare with a trusted digest and size.
"$SSD_TMP/release-stream-verifier" "$SHA256" "$SIZE" < archive.tar.gz

# Print the digest and size only.
"$SSD_TMP/release-stream-verifier" < archive.tar.gz
```

`SHA256` is 64 lowercase hexadecimal digits without a `sha256:` prefix. `SIZE`
is a decimal byte count of at most 15 digits. Both are checked before input is
read. The result is one line of JSON:

```json
{"schema":"semaprax.stream-verification.v1","status":"verified","bytes":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}
```

| Exit | Status | Stream |
| --- | --- | --- |
| 0 | `verified`, or `measured` when no pin was given | stdout |
| 2 | wrong usage, or a failed read; no JSON | stderr |
| 3 | `size-mismatch` or `digest-mismatch`, with the actual values | stderr |

`measured` is not a verification. The pin is the only trust provider: take it
from a manifest that you authenticated separately, not from the same download.

## Reuse

[`src/sha256.spx`](src/sha256.spx) is pure and has no input authority. The caller
keeps the hash, the two halves of the unfinished block and the length. For each
chunk it calls `absorb` and `rest`, and at the end `finish`; `verify` in
[`src/app.spx`](src/app.spx) shows the loop. Chunk segmentation is independent
of SHA block boundaries, within the admitted slice and runtime limits. The
Project uses the
[owned-data stream profile](../../../docs/STREAM-OWNED-DATA-COMMAND-V1.md).

## Limits

- The command reads to the end of the input, even after the pinned size is
  exceeded. An endless input does not finish.
- The signed length field can encode a bit count only through
  1,152,921,504,606,846,975 bytes. A longer input cannot produce a successful
  digest because checked `length * 8` overflows. That boundary is untested.
- Only the native target is selected. `semaprax run` executes the pure `main`,
  not this command.
- The stream profile has no file access. The program cannot read a manifest,
  write a report file or keep a previous one; the shell redirects both streams.
- One run checks one archive.

## Still missing from #3991

- Manifest, `SHA256SUMS` and lock checks joined to this stream in one command.
  The existing inspector still refuses archives over its limit.
- Streaming ZIP and `tar.gz` structure checks: entry names, path traversal,
  expansion limits and decompression (#3924).
- Sigstore or attestation checks, authorized fetches, interface and provenance
  changes, and human-readable reports.
- An installable package, a cold install from a release, and interrupted
  publication tests.
- A maintainer pilot on two release candidates, with throughput, peak memory
  and feedback.

## Regression

```sh
SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py --scratch "$SSD_TMP"
SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py \
  --scratch "$SSD_TMP" --archive semaprax-v0.15.0-aarch64-apple-darwin.tar.gz \
  --sha256 "$SHA256" --size 43930045
```

[`verify.py`](verify.py) is the only code outside `.spx`. It builds the program
in a temporary directory, makes inputs and compares results with `hashlib`. The
cases cover padding and buffer boundaries, one-byte and irregular writes, an
input over 16 MiB, corruption, truncation, malformed pins and a failed read.
The scratch parent must be an existing absolute directory. Segmented-write
tests use POSIX nonblocking pipes and put their deadline on both writes and wait.
