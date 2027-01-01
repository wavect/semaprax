# Release inspector

The [native regression](verify.py) passed locally on macOS arm64 with a
freshly extracted v0.15.0 compiler, synthetic release archives and the
repository lock. It built the executable
once and reused it across all cases. The interpreter, a maintainer pilot,
throughput and peak memory remain untested. The v0.15.0 macOS arm64 archive
is 43,930,045 bytes and exceeds the current 16 MiB input budget (#3991).

Audience: release maintainers and compiler contributors.

[`inspect.spx`](inspect.spx) audits one downloaded release archive against its
aggregate `release-manifest.json` and `SHA256SUMS`, and compares the release
with an earlier one. A second mode compares two `Cargo.lock` files. It works
offline and needs the `semaprax` binary but no compiler checkout.

## Use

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
  names exactly one locked package. The report lists added and removed
  `name version` pairs.

## Limits

- **Nothing is decompressed.** Entry names inside a `tar.gz` are not inspected,
  and the report says so with `"entry_names_checked":false`. Declared sizes can
  lie, so an extractor still needs its own limits. Archive handling from #3924
  is not used.
- Standard input is read whole, up to 16 MiB with the arguments. This is a bound,
  not streaming. Larger archives are refused with exit 2. The
  [streaming verifier](stream/README.md) checks their size and digest against a
  pinned manifest and `SHA256SUMS`, without the structure or change reports.
- Manifests may have 131,072 bytes and 64 artifacts; a report 65,536 bytes.
- The manifest carries no language or CLI interface data, so interface changes
  are not reported. Its `installers` are ignored.
- The lock reader is not a TOML parser or integrity verifier. It assumes the
  usual Cargo-generated line format; it does not authenticate package checksums,
  validate unknown keys, or compare dependency sources. Two locked packages
  with the same name and version but different sources are refused as ambiguous.
- File access of a single-file program is unavailable on Windows.
- The single-file inspector has no fetch mode or reusable package. The
  `semaprax.toml` beside it belongs to a separate Project that
  [shares the streaming verifier's checks](stream/README.md#reuse).

## Cold compiler check

To reproduce the macOS arm64 run, use the [v0.15.0 archive](https://github.com/wavect/semaprax/releases/tag/v0.15.0)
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
```

The fixtures are small synthetic archives sealed by the repository's
`scripts/release-manifest.py` with its real workflow and changelog, plus the
real `Cargo.lock`. They are not published release bytes. Cases cover a wrong
pin, corrupted and truncated bytes, disagreeing sums, path traversal, excessive
expansion, malformed archives, missing dependencies and a refused publication.
The last one blocks the target path; it does not kill the process mid-write.
