# Release inspector

With development compiler `8462fe1bd8` on macOS arm64, the 18 named
release-audit cases passed on the interpreter. The lock regression in
[`verify.py`](verify.py) passed on one native build of the standalone
inspector using the repository's Cargo.lock. The earlier
[cold compiler check](#cold-compiler-check) covered the standalone
inspector before these additions. A maintainer pilot remains open. The v0.15.0 macOS arm64 archive
is 43,930,045 bytes and exceeds the current 16 MiB input budget (#3991).
The [native stream verifier](stream/README.md#use) can check this entire
archive and print a receipt identifying the pinned release and commit.
The inspector can [compare releases from that receipt](#inspect-a-large-archive-from-its-receipt).
No run of the receipt mode is recorded yet.

Audience: release maintainers and compiler contributors.

[`inspect.spx`](inspect.spx) audits one downloaded release archive against its
aggregate `release-manifest.json` and `SHA256SUMS`, and compares the release
with an earlier one. A second mode compares two `Cargo.lock` files. It works
offline and needs the `semaprax` binary but no compiler checkout.

## Verify small archives in a Project

[`verify_archive`](audit/app.spx) is an effect-free SEMAPRAX function in
the [release-audit Project](semaprax.toml). Pass five borrowed byte slices
in order, containing the release manifest, SHA256SUMS, the independent
lowercase manifest pin, the artifact name and the complete archive.

A positive result counts every member, including directories. The function
checks the pin before parsing the manifest, matches the inventory and
sums, then checks the archive's size and digest before decoding. It writes
nothing. Publish a report only after the function succeeds.

| Result | Reason |
| --- | --- |
| -1 through -4 | Wrong manifest pin, invalid manifest, missing artifact or inconsistent sums, respectively |
| -5 or -6 | Size or SHA-256 mismatch, respectively |
| -7 | Name lacks a supported lowercase suffix |
| -8 | Invalid or unsupported archive, path or member data |
| -9 | Empty inventory or exceeded size, count or decoder limit |

The supplied archive and the accepted decoded total each fit in 65,536
bytes. One to sixteen members are allowed. The [ZIP check](audit/zip.spx)
preflights names and total decoded size, then reads each stored or deflated
entry through the final CRC and extent checks. The [TAR check](audit/tar.spx)
uses [std.tar](../../std/tar/README.md) to decode a single GZIP member
with a 131,072-byte internal limit. Its stricter 65,536-byte acceptance
limit includes headers and padding. It then validates the TAR inventory.
The archive libraries compare paths by exact bytes. This check grants no
permission to extract files or trust a publisher.

Run the [pinned fixtures](audit/tests.spx) with
`semaprax test examples/release-inspector`. They include a ZIP whose
second member has a bad CRC even though the archive digest matches the
manifest. For larger distributions use the [stream verifier](stream/README.md)
for size and digest. Its [archive receipt](stream/README.md#verify-release-identity-and-archive-structure-together)
also checks GZIP integrity and TAR members in the same pass.

## Use the standalone command

Run it in the directory that holds the inputs. Paths are relative to it, and
the report goes below the directory that `--allow-write` names.

```sh
semaprax run inspect.spx --native --allow-write out -- \
  release old/release-manifest.json new/release-manifest.json new/SHA256SUMS \
  "$PIN" semaprax-v0.10.1-x86_64-unknown-linux-gnu.tar.gz json out/report.json \
  < new/semaprax-v0.10.1-x86_64-unknown-linux-gnu.tar.gz

semaprax run inspect.spx --allow-write out -- \
  locks old/Cargo.lock new/Cargo.lock human out/locks.txt
```

Use `--native` for archives within the input limit. The interpreter has a fixed step budget that
hashing several megabytes exceeds.

| Exit | Meaning |
| --- | --- |
| 0 | inputs verified, report published and printed; it may list changes |
| 1 | run-time failure, such as a failed write |
| 2 | wrong usage, or an input that is unreadable or malformed |
| 3 | integrity refusal; stderr names the reason |

The program validates its inputs before replacing the report and prints only
after publication. A refusal before publication leaves the previous report in
place. Output delivery can fail after replacement, and an I/O failure during
rename can leave publication uncertain on some filesystems; exit status alone
does not prove which report is present. The write is not a durability guarantee.

### Inspect a large archive from its receipt

`receipt` takes the same arguments as `release`, but reads one receipt from the
[stream verifier](stream/README.md#use) instead of the archive. Together they
check an archive over 16 MiB and compare its release with an earlier one.
Build the verifier first, then run this in the directory that holds the inputs:

```sh
NAME=semaprax-v0.15.0-aarch64-apple-darwin.tar.gz
# The extra dot keeps the final line end, which $(...) would remove.
MANIFEST=$(cat new/release-manifest.json; printf .)
SUMS=$(cat new/SHA256SUMS; printf .)
"$SSD_TMP/release-stream-verifier" "$PIN" "${MANIFEST%.}" "${SUMS%.}" "$NAME" \
  archive-receipt < "new/$NAME" |
  semaprax run inspect.spx --allow-write out -- \
    receipt old/release-manifest.json new/release-manifest.json new/SHA256SUMS \
    "$PIN" "$NAME" json out/report.json
```

For a ZIP archive, pass `receipt` instead of `archive-receipt` to the verifier.

The inspector repeats the pin, manifest and sums checks. It then rebuilds the
receipt from the pinned manifest and requires the same bytes, including the
final line end. Any difference gives exit 3 and keeps the previous report. A
verifier that refuses the archive prints no receipt, so the pipe ends in exit 3
too; its own message on stderr has the reason.

| Receipt | `integrity` | `entry_names_checked` | Added to the report |
| --- | --- | --- | --- |
| `receipt` | `receipt` | `false` | nothing |
| `archive-receipt` | `receipt` | `true` | `entries` and `file_bytes` |

**A receipt is not signed.** Anyone who has the manifest can write one. Pipe it
directly from a verifier that you built, and do not accept a receipt file from
someone else. The report therefore says `receipt`, not `verified`. The manifest
cannot confirm `entries` and `file_bytes`; the inspector only checks that they
are canonical and within the verifier's limits.

## Trust

`$PIN` is the lowercase SHA-256 of the new `release-manifest.json`. It is the
only trust provider, so get it from a channel other than the download. The new
manifest is not parsed until it matches. It then vouches for the archive's size
and digest, and `SHA256SUMS` must agree for every archive it lists.

The earlier manifest is not pinned: it supplies only the "from" values.
Sigstore bundles and attestations are not verified; see the
[release process](../../docs/RELEASE-PROCESS.md) for those.

## Checks

- **Manifest:** schema, tag and version agreement, and unique names and
  platforms. The report covers version, commit, changelog digest, required
  checks and the digest of each platform.
- **ZIP:** end record, directory bounds, matching local and central names, no
  absolute, `..`, drive or backslash names, at most 4,096 entries and 512 MiB of
  declared expansion.
- **`tar.gz`:** gzip header and the 512 MiB limit on the declared size.
- **Locks:** within the supported line-oriented inventory subset, each dependency
  names exactly one locked package. The report lists removed and added
  `name version` pairs, then changes to packages in both locks in key order.
  A changed or newly absent field produces `source changed` or
  `checksum changed`, in that order. Both output formats omit the field
  values because a source URL may contain credentials. An unchanged
  name and version can still produce both rows.

## Limits

- **The standalone command does not decompress entries.** It skips names
  inside a `tar.gz`,
  and the report says so with `"entry_names_checked":false`. Declared sizes can
  lie, so an extractor still needs its own limits. Archive handling from #3924
  is not used.
- Standard input is read whole, up to 16 MiB with the arguments. This is a bound,
  not streaming. Larger archives are refused with exit 2. Inspect those
  [from a receipt](#inspect-a-large-archive-from-its-receipt), which needs the
  separately built native stream verifier.
- Manifests may have 131,072 bytes and 64 artifacts; a report 65,536 bytes.
- The manifest carries no language or CLI interface data, so interface changes
  are not reported. Its `installers` are ignored.
- The lock reader compares declarations in Cargo-generated line format.
  Use a `[[package]]` header, then quoted name and version, followed by
  optional source and checksum lines. Local entries may omit both. Registry
  and sparse sources require a checksum. Git sources may omit it. A checksum
  has 64 lowercase hexadecimal digits. Duplicate fields or malformed lines
  cause exit 2. A missing registry checksum or repeated name and version
  causes exit 3. The same rules apply to both locks. This comparison does
  not parse arbitrary TOML, validate unknown keys, or fetch or authenticate
  package bytes. Older locks with checksums in a separate metadata table
  are outside this subset.
- File access of a single-file program is unavailable on Windows.
- The single-file inspector has no fetch mode or reusable package. The
  `semaprax.toml` beside it belongs to a separate Project that
  [shares the streaming verifier's checks](stream/README.md#reuse).

## Cold compiler check

To reproduce the earlier macOS arm64 run, use checkout
[`09c740b724`](https://github.com/wavect/semaprax/tree/09c740b72485b33c7eca61ca491b2267d9b46232) and the [v0.15.0 archive](https://github.com/wavect/semaprax/releases/tag/v0.15.0)
and a private scratch parent. Run the following in a subshell from the
repository root. The test driver needs the checkout to make fixtures. The
released compiler builds the copied source from a fresh directory, with no
development compiler or package cache on the path.

```sh
(
  set -eu
  release=semaprax-v0.15.0-aarch64-apple-darwin
  archive="$DOWNLOADS/$release.tar.gz"
  cold=$(mktemp -d "$SSD_TMP/inspect.XXXXXXXX")
  test "$(shasum -a 256 "$archive" | cut -c1-64)" = f0ee1e107e3eca786f2184841eede59c193af802502ae0a4dd2a30f54f8bc5d9
  tar -xOzf "$archive" "$release/semaprax" > "$cold/semaprax"
  test "$(shasum -a 256 "$cold/semaprax" | cut -c1-64)" = 80e32e311fda463f54b558dc3498d12a30eb2081d4eace413727276ab737936a
  chmod 700 "$cold/semaprax"
  mkdir "$cold/home"
  env -i HOME="$cold/home" PATH=/usr/bin:/bin TMPDIR="$cold" SPX="$cold/semaprax" \
    "$(command -v python3)" -IB examples/release-inspector/verify.py --native
)
```

The archive pin comes from the release asset metadata. The executable pin
identifies the exact bytes tested. Neither verifies publisher identity.
The cold check exercised the single-file inspector only. The streaming
project uses APIs added after that release.

## Code outside `.spx`

[`verify.py`](verify.py) is the test driver. It makes fixtures, carries bytes
and compares results, and the inspector does not use it. SHA-256 is copied from
[`std.crypto`](../../std/crypto/src/crypto.spx), because a single file cannot
import it. The compiler provides the JSON functions, and the host provides
files, arguments and standard streams.

## Regression

```sh
SPX=/path/to/semaprax python3 examples/release-inspector/verify.py
SPX=/path/to/semaprax python3 examples/release-inspector/verify.py --native
SPX=/path/to/semaprax python3 examples/release-inspector/verify.py --native \
  --stream "$SSD_TMP/release-stream-verifier"
```

The first two forms test the receipt mode with receipts that the driver builds
itself, and with altered, truncated and mismatched ones. `--stream` takes the
absolute path of the [built verifier](stream/README.md#use). It also makes a
synthetic `tar.gz` over 16 MiB, requires the `release` form to refuse it, and
inspects both of its real receipts.

The fixtures are small synthetic archives sealed by the repository's
`scripts/release-manifest.py` with its real workflow and changelog, plus the
real `Cargo.lock`. They are not published release bytes. Cases cover a wrong
pin, corrupted and truncated bytes, disagreeing sums, path traversal, excessive
expansion, malformed archives, missing dependencies and a refused publication.
The refused publication case blocks the target path.

### Interrupted publication

On POSIX, the native regression also limits each interrupted writer to a
64-byte file with `RLIMIT_FSIZE`. The process receives `SIGXFSZ` during
staging. The driver requires a partial file containing exactly the first
64 bytes of the expected lock report, empty stdout and an unchanged
destination. It tries both a previously published report and an absent
destination. It retries without the limit while the abandoned files still
exist and compares the new report with an uninterrupted run.

A focused run passed on macOS 26.5.1 arm64 using the native inspector
built with compiler revision `8462fe1bd8` for the lock checks. The inputs
were the repository lock and a synthetic package version change. This
tests interruption before rename. It does not test a power failure, storage
durability or a failure after rename.

Keep the output directory private. A terminated writer can leave a partial
report under a temporary name. Read only the chosen destination. To clean
up, first stop writers and confirm which files belong to the interrupted
invocation. The test removes its own private scratch directory after the
children exit. Never remove another writer's staging files by wildcard.
