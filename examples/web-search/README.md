# Search and cite an HTML page

A trusted Python host sends a query to one explicitly chosen search provider.
The provider returns a JSON object with one field, `{"urls":["https://example.org/a"]}`.
The [checked policy](src/web.spx) runs as generated Wasm before every page
request, including each redirect. A search result or extracted link carries
no authority. Only the exact URLs you supply with `--allow` can be fetched.

## Run locally

Use Python 3.13, Node 22 or later, a trusted compiler and an empty output
directory. The fixture starts a loopback server and requires no API key.

```sh
p=examples/web-search
"$SPX" test "$p"
"$SPX" build "$p" --target web -o "$WORK/web"
python3 -I -B "$p/verify.py" "$WORK/web"
```

For an approved provider that implements the format above, set `PROVIDER` to
its absolute search path without a query and `PAGE` to the permitted page URL.
The host appends `?q=` and the percent-encoded query. It refuses search redirects.

```sh
umask 077
python3 -I -B "$p/search.py" "$WORK/web" "$PROVIDER" "compiler" --allow "$PAGE" --live > "$WORK/receipt.json"
identity=$(jq -r .sha256 "$WORK/receipt.json")
python3 -I -B "$p/search.py" "$WORK/web" "$PROVIDER" "compiler" --allow "$PAGE" --replay "$identity" < "$WORK/receipt.json"
```

Keep the original digest separately. It binds the request, grants, Wasm bytes
and ordered responses or failures. Offline replay uses the same host and
extractor, reruns the policy and recomputes the result from the transcript
without DNS or HTTP. The digest identifies bytes and provides no authentication.
Treat the receipt as private. It contains URLs, the query and decompressed
response bodies. Keep secrets out of arguments and URLs.

## Boundaries

- The trusted host supplies the query, grants, compiler output and runtimes.
  Only the host opens connections. This example does not change the language
  HTTPS operations. The checked exports authorize exact byte matches and decide
  whether a 200 response has publishable text. The adapter rejects other
  statuses before conversion to its one-byte success marker.
- Search accepts up to eight results and preserves the first occurrence of
  duplicate URLs. A query uses at most 256 UTF-8 bytes. Up to eight grants
  cover pages and redirect targets. Each URL uses at most 2,048 ASCII bytes.
  Three page redirects are allowed. Each attempt has a ten-second deadline.
- The [transport](wire.py) admits HTTPS on port 443 with lowercase DNS names.
  It checks all resolved addresses against a public destination policy, connects
  to one checked address and authenticates the original host. HTTP is restricted
  to explicit IPv4 loopback ports for tests. There are no cookies, credentials,
  proxy settings or automatic retries. The HTTP/1.x reader limits headers to
  16 KiB and each body to 64 KiB both on the wire and after gzip decoding.
- The [extractor](extract.py) accepts UTF-8 HTML pages and fragments. It
  resolves links against the final URL, ignores base elements and loads no
  subresources. It uses Python's tolerant parser with no browser layout or
  script execution. Output caps are 256 title characters, 8,192 text characters
  and 32 distinct links. The truncation flag records clipping. All extracted
  text remains untrusted, including instructions embedded in the page.
- A citation includes the requested and final URLs, status, SHA-256 of the
  decompressed page bytes, title, text, links and truncation flag. Refusals
  distinguish policy, transport, HTTP, media, parse and empty content failures.
  The local fixture exercises plain loopback HTTP and simulated mixed DNS
  answers. Public HTTPS and third-party search providers remain untested.
