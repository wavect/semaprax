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

In a separate run, the release mode below passed four project tests,
segmented input, a synthetic archive over 16 MiB and malformed metadata
checks with optimized compiler `e0f1883049eb` on macOS arm64. With the
manifest pins taken from GitHub release asset metadata it returned
`release-verified` for both archives. The v0.15.0 check took 0.853 s
(1,769,472 bytes peak RSS), and v0.14.0 took 0.742 s (1,785,856 bytes).
This cross-check uses one publisher and provides no independent identity
verification. It does not inspect the tar entries.

After moving hashing to `std.crypto`, the native run with the macOS arm64
development compiler `c8b56e201844` passed six project cases, including
segmentation and the pinned byte ceiling. The [driver](verify.py) also
rejected excess bytes before the pipe writer closed in both pinned modes.
It verified v0.15.0 in 0.843 s and v0.14.0 in 0.752 s. Both native processes
reached 1,753,088 bytes peak RSS by wait4. These individual measurements
include neither compilation nor network access.

The [release inspector](../README.md) reads a whole archive and stops at 16 MiB.
This Project checks the size and SHA-256 of a streamed archive through one
reused 4096-byte buffer, against a direct pin or a pinned release manifest. It
can also [check compressed TAR structure](#check-a-compressed-tar-archive)
under either a direct pin or a [manifest-backed archive receipt](#verify-release-identity-and-archive-structure-together).

## Use

For a host-granted HTTPS download to a new file, see the
[download adapter](../download/README.md). The `download` command emits a
checked request. The adapter verifies the staged file before publication.

```sh
cd examples/release-inspector/stream
semaprax build --manifest-path semaprax.toml --target native --output "$SSD_TMP/release-stream-verifier"

# Compare with a trusted digest and size.
"$SSD_TMP/release-stream-verifier" "$SHA256" "$SIZE" < archive.tar.gz

# Print the digest and size only.
"$SSD_TMP/release-stream-verifier" < archive.tar.gz
```

To check an archive against its release, pass the text of both release files:

```sh
# The extra dot keeps the final line end, which $(...) would remove.
MANIFEST=$(cat release-manifest.json; printf .)
SUMS=$(cat SHA256SUMS; printf .)
"$SSD_TMP/release-stream-verifier" "$MANIFEST_SHA256" "${MANIFEST%.}" "${SUMS%.}" \
  "$ARCHIVE" < "$ARCHIVE"
```

`MANIFEST_SHA256` is the trust pin. Before reading the archive, the program:

1. compares the pin with the SHA-256 of the manifest text, and parses it only
   after they match;
2. checks the schema, that the tag is `v` plus the canonical numeric version,
   and the name, size and digest of each of at most 64 artifacts; names are
   unique, nonempty printable ASCII without quotes or backslashes;
3. requires exactly one artifact with the given name, and one matching
   `SHA256SUMS` line for every artifact.

It then streams the archive and compares its size and digest with the manifest.

To identify the verified archive in a machine-readable report, append
`receipt` as a fifth argument.

```sh
"$SSD_TMP/release-stream-verifier" "$MANIFEST_SHA256" "${MANIFEST%.}" "${SUMS%.}" \
  "$ARCHIVE" receipt < "$ARCHIVE"
```

Before reading stdin, this form also checks the selected basename (1–255
bytes) and platform (1–96 bytes). Both start with an ASCII letter or digit.
The rest can also contain dots, underscores and hyphens. Consecutive dots
and escapes are forbidden. The commit must be 40 lowercase hex digits and
the changelog field must contain `sha256:` followed by 64 lowercase hex
digits. Malformed receipt fields give exit 2. A failed integrity check gives
exit 3. Neither writes a receipt.

After the final byte and verification, one line of
`semaprax.release-receipt.v1` JSON records `status` (`release-verified`),
`manifest_sha256`, `archive`, `platform`, `tag`, `version`, `commit`,
`changelog_section_digest`, and the measured `bytes` and `sha256`. The
manifest pin authenticates the declarations only to the extent that the
caller trusts that pin. The verifier checks neither publisher identity nor
the changelog contents.

In the two-argument form, `SHA256` is 64 lowercase hexadecimal digits without a `sha256:` prefix. `SIZE`
is a decimal byte count of at most 15 digits. Both are checked before input is
read. The result is one line of JSON:

```json
{"schema":"semaprax.stream-verification.v1","status":"verified","bytes":3,"sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}
```

| Exit | Status | Stream |
| --- | --- | --- |
| 0 | `verified`, `release-verified`, or `measured` when no pin was given | stdout |
| 2 | wrong usage, a malformed manifest or a failed read; no JSON | stderr |
| 3 | `size-mismatch` (input too short) or `digest-mismatch`, with the actual values | stderr |
| 3 | `size-exceeded`, with `declared_bytes` only | stderr |
| 3 | wrong manifest pin, unlisted archive or disagreeing sums; a sentence, no JSON | stderr |

With a pin or a manifest, the program refuses at the first chunk that exceeds
the declared size. It does not hash that chunk or read further, so the report
has no `bytes` or `sha256`:

```json
{"schema":"semaprax.stream-verification.v1","status":"size-exceeded","declared_bytes":3}
```

The writer may then get a broken pipe (`SIGPIPE`).

`measured` is not a verification. The pin is the only trust provider: take it
from a manifest that you authenticated separately, not from the same download.

### Verify release identity and archive structure together

For a listed `.tar.gz` file, pass `archive-receipt` as the fifth
argument. Supply the manifest text and sums exactly as in [Use](#use).

```sh
"$SSD_TMP/release-stream-verifier" "$MANIFEST_SHA256" "${MANIFEST%.}" "${SUMS%.}" \
  "$ARCHIVE" archive-receipt < "$ARCHIVE"
```

This form checks the pin, metadata, exact filename, suffix and sums
before reading stdin. It verifies the size and SHA-256 of the same
compressed bytes it feeds to the [bounded GZIP and TAR checks](#check-a-compressed-tar-archive).
On success it prints one `semaprax.release-archive-receipt.v1` line.
The line includes all release receipt fields, plus `entries` and
`file_bytes` for the member count and total regular-file size.
No files are extracted. An earlier `receipt` alone attests only the
release metadata and compressed bytes.

Check the exit code before accepting a receipt. A failure leaves
stdout empty. A malformed name or unsupported suffix gives exit 2.
Integrity or structure failure gives exit 3. In particular, a
`semaprax.stream-archive.v1` diagnostic on stderr can say `verified`
for the byte check while a nonzero GZIP or TAR fault prevents issuance.
An overlong stream gives the size-exceeded diagnostic. The same
independent trust requirement for the manifest pin applies.

A local macOS arm64 run on the [published v0.15.0 archive](#local-archive-results)
verified 43,930,045 compressed bytes in 7.773 s. The native process
used 1,998,848 bytes peak RSS by `wait4`. Its eight entries and
99,890,722 regular-file bytes matched an independent Python `tarfile`
listing. The manifest pin came from saved GitHub asset metadata.
All 43 [combined cases](archive_receipt_cases.py) passed, including a
correctly pinned archive containing an unsafe path, a split header,
a damaged trailer and refusals with stdin held open. The local timing
excludes build, transfer and independent listing.

## Check a compressed TAR archive

Use a trusted size and digest. The final argument selects a separate
structure check in the same pass over stdin.

```sh
"$SSD_TMP/release-stream-verifier" "$SHA256" "$SIZE" tar.gz < "$ARCHIVE"
```

[Checked source](src/app.spx) hashes the compressed bytes and feeds the
[sliding input window](src/window.spx) to [std.zip](../../../std/zip/README.md).
[std.tar](../../../std/tar/README.md) checks each decoded chunk. It retains
headers for path comparisons and skips member bodies. It never extracts
a file or interprets a member name as a host path.

Read all three findings in the `semaprax.stream-archive.v1` JSON report.

- `status` describes the compressed bytes alone. A malformed archive can
  have status `verified` when it matches the supplied digest and size.
- `gzip_fault` checks the single GZIP member, including CRC and decoded
  size. Only DEFLATE with no flags or an optional filename is supported.
- `tar_fault` checks the decoded prefix through its last available byte.
  An incomplete GZIP stream can also leave TAR incomplete. Only regular
  files and directories are admitted. Unsafe paths, duplicates, links,
  extension headers, nonzero padding and missing end blocks are refused.

Only a matching pin and two zero faults give exit 0 and a report on
stdout. A refusal goes to stderr with exit 3. As in the two-argument
form, exceeding the pin stops the reader immediately with `size-exceeded`.
`entries` counts directories and files. `file_bytes` sums file sizes
without headers or padding. Both counts are zero on a structure fault.
This checks the archive envelope. It says nothing about whether a member
is safe to run or whether a particular filesystem would alias two names.

The application allocates a 73,728-byte input window, a 33,908-byte
decoder and 128,576 bytes of TAR state. The runtime supplies a separate
4,096-byte stdin buffer. The limits are 536,870,912 decoded bytes including
padding, 256 entries, 67,108,864 units of DEFLATE block work and 2,097,152
units of path comparison work. The GZIP header must fit in 4,096 bytes.

### Local archive results

On macOS arm64, two runs on the pinned
[v0.15.0 release](https://github.com/wavect/semaprax/releases/tag/v0.15.0)
archive `semaprax-v0.15.0-aarch64-apple-darwin.tar.gz` took 8.03 s and
8.055 s. The second run measured 1,982,464 bytes peak RSS with `wait4`.
Both verified 43,930,045 compressed bytes, eight entries and 99,890,722
file bytes. A separate `tar -tvzf` listing agreed on the totals. The
SHA-256 pin below matched the saved release asset metadata and SHA256SUMS.
They come from the same publisher. These checks do not establish its identity.

```sh
SHA256=f0ee1e107e3eca786f2184841eede59c193af802502ae0a4dd2a30f54f8bc5d9
"$SSD_TMP/release-stream-verifier" "$SHA256" 43930045 tar.gz < "$ARCHIVE"
```

Changing only the first trailer CRC byte produced `digest-mismatch` and
GZIP fault 7. The verifier withheld both counts. All 210
[synthetic cases](archive_cases.py) passed, including a one-byte final
chunk, split headers, late path conflicts, the member limit and declared
expansion above the cap. The test did not inflate 512 MiB of data.

### Preserve a report

Shell redirection truncates an existing report before checking starts.
Use the [publication adapter](publish_archive.py) with absolute paths and
a trusted verifier in a directory you control.

```sh
python3 publish_archive.py "$SSD_TMP/release-stream-verifier" "$ARCHIVE" \
  "$SHA256" "$SIZE" "$REPORT"
```

The adapter supplies stdin and stages stdout beside the destination.
It replaces the report only after exit 0, nonempty output and a successful
file sync and close. A refusal leaves the previous report intact. The [publication tests](test_publish_archive.py)
covered a valid replacement, refusals, empty and partial output, and aliases.
A killed
adapter can leave an unpublished temporary file. The adapter assumes a
single writer and trusted parent directories. It does not guarantee
directory durability after power loss.

## Reuse

The [standard library](../../../std/crypto/README.md) owns the digest
state and block processing. The [command](src/app.spx) keeps the hash,
two halves of the unfinished block and the byte count. It calls
`stream_absorb` and `stream_rest` on each borrowed chunk before advancing,
then `stream_finish` at EOF. [Local helpers](src/sha256.spx) validate
the pin format, size and chunk budget. The
Project uses the
[owned-data stream profile](../../../docs/STREAM-OWNED-DATA-COMMAND-V1.md).

[The policy module](src/policy.spx) checks lowercase hexadecimal digits and
tests whether the next input chunk fits the byte budget. Both the verifier
and [a scalar consumer](policy-check/src/app.spx) can use the same local
`release.policy` 0.1.0 package.

With development compiler `eba04e67d805` on macOS arm64, six audit cases,
six stream cases and the scalar boundary check passed. Explicit lock
verification refused a changed subject at the same version and a truncated
subject. Both subject versions preserved the clock permit and the command
rejected it. The native verifier checked the pinned v0.15.0 and v0.14.0
archives in 0.857 s and 0.737 s, respectively, with 1,753,088 bytes peak
RSS per process. These were individual offline runs against cached
distribution files and release metadata.

The checked-in stream project uses the module directly. To exercise the
[offline package route](../../../docs/PROJECT-DEPENDENCIES-V1.md#owned-data-stream-commands),
run the [regression](#regression) without `--consumer-only`. In scratch,
[verify.py](verify.py) adds the required report entry point to a copy of the
module, creates the package once and vendors those bytes in both projects.
It removes the local module from the stream project before linking. It writes
and verifies each lock, checks the scalar boundaries and builds the native
command from the vendored package. No registry is required.

The [release-audit project](../semaprax.toml) shares the source files for
the parser, digest helpers and policy. Its
[`expected_size`](../audit/app.spx) checks a pinned manifest and the sums
and returns the expected archive size or the negated fault. Its
[tests](../audit/tests.spx) cover success, a bad pin, a replaced or malformed
manifest, an unlisted name and missing sums. For small inputs the same
Project also [checks the actual archive](../README.md#verify-small-archives-in-a-project)
and its decoded members. The stream command does not run that check.

Packaging the entire parser remains open. A subject takes one source file
without imports. Packaging [manifest.spx](src/manifest.spx) returns
`SPX-G172` because it imports the standard library and local helpers.
The audit project's `owned-data-api.v1` profile also refuses vendored
subjects with `SPX-J100`.

## Limits

- With a declared size, the command reads at most one chunk, up to 4096 bytes,
  that goes past it. Without a pin it reads to the end, so an endless input does
  not finish.
- There is no time limit. An input that stays open without exceeding the
  declared size makes the command wait, also when it has exactly that size:
  only the end of the input confirms it.
- The signed length field can encode a bit count only through
  1,152,921,504,606,846,975 bytes. A longer input cannot produce a successful
  digest because checked `length * 8` overflows. That boundary is untested.
- Only the native target is selected. `semaprax run` executes the pure `main`,
  not this command.
- The stream profile has no file access, so the manifest and sums are arguments.
  All arguments together may have 65,536 bytes; more is exit 2. Other local
  users may see arguments in the process list. The operating system may set a
  lower limit.
- The program has no filesystem grant. Its optional publication adapter
  handles the selected report path.
- The four-argument release form omits the archive name and ignores the
  commit, changelog digest and platforms. No release form checks
  installers or required checks, or compares an earlier release.
- One run checks one archive.

## Still missing from #3991

- Lock checks joined to this stream. To compare the release with an earlier
  one, pipe a receipt into the
  [release inspector](../README.md#inspect-a-large-archive-from-its-receipt).
  That takes two commands; this one still makes no comparison.
- Streaming ZIP structure checks.
- Sigstore or attestation checks, authorized fetches, interface and provenance
  changes, and human-readable reports.
- Packaging the parser and digest helpers, a cold install of the stream
  project from a release and crash recovery during publication.
- A maintainer pilot on two release candidates, with throughput, peak memory
  and feedback.

## Regression

For the structure and publication checks, run these from the stream
project directory with the native binary built above and temporary
storage on the external SSD.

```sh
export TMPDIR="$SSD_TMP"
python3 archive_cases.py "$SSD_TMP/release-stream-verifier"
python3 archive_receipt_cases.py "$SSD_TMP/release-stream-verifier"
python3 test_publish_archive.py "$SSD_TMP/release-stream-verifier" --scratch "$SSD_TMP"
```

For a measured structure check, pass `--tar-totals ENTRIES:FILE_BYTES`
once per archive to `verify.py`. Supply independently established totals.
For a manifest-backed structure check, use `--archive-receipt ENTRIES:FILE_BYTES`
with `--release DIR --manifest-sha256 "$MANIFEST_SHA256"`. Give one pair of
totals per archive and omit `--receipt` and `--tar-totals`.

```sh
SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py --scratch "$SSD_TMP"
SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py \
  --scratch "$SSD_TMP" --archive semaprax-v0.15.0-aarch64-apple-darwin.tar.gz \
  --sha256 "$SHA256" --size 43930045

# Only the second consumer and the package refusals, without a native build.
SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py \
  --scratch "$SSD_TMP" --consumer-only
```

Add `--release DIR --manifest-sha256 "$MANIFEST_SHA256"` to check the real
archives in release mode. `DIR` holds `release-manifest.json` and `SHA256SUMS`,
and each archive must keep its published file name. Add `--receipt` to
compare the full receipt. The receipt regression also checks exact output
bytes, segmented input and early refusal with stdin still open.

One offline run per archive on macOS arm64 measured the verifier process
with `wait4`. For v0.15.0 (43,930,045 bytes) it took 0.852 s with peak RSS
of 1,785,856 bytes. For v0.14.0 (37,928,158 bytes) it took 0.771 s with
peak RSS of 1,769,472 bytes. These local runs exclude acquisition and build
time.

The [driver](verify.py) builds the program
in a temporary directory, makes inputs and compares results with `hashlib`. The
cases cover padding and buffer boundaries, one-byte and irregular writes, an
input over 16 MiB, corruption, truncation, malformed pins and a failed read.
Release cases add wrong manifest pins, malformed manifests, unlisted or repeated
names, disagreeing sums and oversized arguments. In both modes, oversized cases
keep the input pipe open and require the refusal within 60 seconds, without an
end of input.
The scratch parent must be an existing absolute directory. Segmented-write
tests use POSIX nonblocking pipes and put their deadline on both writes and wait.
