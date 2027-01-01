# Download a release to a new file

The [checked release inspector](../stream/src/app.spx) issues a
`semaprax.download.v1` request for one release and a new archive. A trusted
[POSIX host](fetch.py) supplies the HTTPS endpoint and directory separately.
The inspector reads the staged file through its existing 4,096-byte
[stream verifier](../stream/README.md) before the host publishes it.

## Try it on loopback

Use Python 3.13, OpenSSL and an absolute empty work directory on a local
filesystem that supports hard links. From the repository root run

```sh
p=examples/release-inspector
"$SPX" build --manifest-path "$p/stream/semaprax.toml" --target native --output "$WORK/verifier"
mkdir "$WORK/fixture"
python3 -I -B "$p/download/verify.py" "$WORK/verifier" "$WORK/fixture"
```

The fixture creates a temporary CA, local server certificate and synthetic
release files in that directory. Use a fresh directory for each run.

## Host API

From a trusted host with this directory on its import path, supply the
absolute path to the executable you built. Obtain the expected digest
independently. The host chooses the exact TLS name, numeric address, port,
request target and TLS configuration. The transport does no name resolution.

```python
import ssl
from fetch import acquire
from transport import Grant

release = Grant(host, 443, target, address, ssl.create_default_context())
report = acquire(verifier, release, private_directory, "release.tar.gz",
                 64 * 1024 * 1024, expected=sha256, timeout=30,
                 cancelled=stop_event.is_set)
```

For offline replay pass `None` instead of `release` and supply
`replay=local_binary_file`. Replay uses the same ceiling and checks before
publication. It consumes the caller's local stream from its current position.

The host first invokes `verifier download LIMIT SHA256_OR_DASH` and checks
the returned roles, ceiling and pin policy. A limit is 1 byte to 1 GiB.
A pin is 64 lowercase hex characters. Omitting it measures the digest only.
The command itself performs no network or filesystem operation.

- The [transport](transport.py) uses one HTTP/1.0 GET over authenticated TLS.
  It accepts 200 with a single Content-Length or a clean TLS close, rejects
  redirects, compression and transfer encodings, and supplies no cookies,
  proxy settings or authorization headers. It waits for the consumer after
  every block of at most 16 KiB. Headers are limited to 16 KiB.
- Give the host a trusted, private directory and one new basename. It opens
  the directory once, stages a random file there with mode 0600, syncs and
  verifies its bytes, then creates the destination with a no-replace hard
  link. A competing destination survives. Protect the directory from writers
  that can alter staging files. Cleanup after a crash or an unlink failure
  can leave a private staging file. Directory crash durability is unverified.
- A monotonic deadline covers the request, transfer and verifier. Cancellation
  is cooperative between blocks, during network waits and before publication.
  Local reads, writes, sync and verification already underway can delay
  cancellation. Use a bounded local reader for replay.
- Success returns only `bytes`, `sha256` and `peak_block`. The latter measures
  the largest delivered body block. Failures use fixed codes from
  `transport.Failure`. The first refusal takes precedence over cleanup.

The local macOS arm64 fixture transferred 65,536 and 6,291,473 bytes with
the same 16,384-byte peak block. Python traced allocation peaks were 256,812
and 71,307 bytes respectively, including the loopback server and excluding
the prebuilt inputs, TLS native allocations and verifier process. The
fixture also compared complete file contents and offline replay. Public
servers, Windows, browser targets and deployment by a maintainer are untested.
