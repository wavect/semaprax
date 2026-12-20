# Exact driver deltas

The optional `semaprax.driver-delta.v1` packet retains one exact UTF-8 base
and ordered named outputs. Each row either stores the full source or replaces
one half-open range of the base. Offsets count bytes and must be UTF-8
boundaries. The encoder chooses the shorter JSON row, with raw rows as the
fallback. One digest binds all identities, order and expanded bytes. A separate
hash binds the base. The decoder requires an independently expected ordered
identity list and rejects stale, reordered, duplicate, malformed and oversized
inputs, noncanonical JSON, noncanonical row choices and failed reconstruction.
It neither writes files nor decides whether source code is safe or authorized.

From the repository root, run the focused codec tests with
`python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/kodo -p test_driver_delta.py`.
With the pinned local tokenizers cached and the Kōdo Git object store available,
run `python3 -I -B benchmarks/cross-language-v1/kodo/measure_delta.py --kodo "$KODO"`.
Use an absolute checkout path. The script reads pinned upstream Git objects and
reconstructs the exact 40 SEMAPRAX and 40 Kōdo single-observation programs. It
compares every source hash, result and prior native observation with the paired
and matched receipts. It does not rerun programs or authorize deployment.

For both languages and each task the output counts exact single-source and
batch frames under both pinned vocabularies. Cold totals charge the full
fixture-independent decoder description for every request. Repeated totals
charge the description once and each independently framed single-source
packet. Batch totals charge the description and one packet. The raw comparison
uses the same codec, a separate shorter raw-only description and no redundant
base source. Each count includes JSON framing, source hashes and final LF.
This comparison measures source transport and says nothing about intrinsic
language syntax, generated output, runtime or model accuracy.

## Choosing a representation

The sender can measure both candidates before sending a single byte. From
this directory, with tiktoken 0.12.0 and the pinned vocabularies installed,
use the following Python API.

```python
from measure_delta import choose_packet
from driver_delta import unpack

files = [("one", b"first input\n"), ("two", b"second input\n")]
mode, description, wire, tokens = choose_packet(files, "cl100k_base")
assert unpack(wire, ["one", "two"]) == files
```

The count covers `description + wire` including the final LF. Pass `cold=False`
only if the receiver already has both decoder descriptions. The selector
checks reconstruction and prefers raw on token ties. If a valid batch exceeds
one mode's wire limit, the other mode can still be selected. If neither fits,
selection fails. The decoder uses only the wire and the independent ordered
IDs. The digest cannot authenticate a sender.

In the [measured cases](local-delta.json), the selected cold packet was raw
for every single program and delta for every same-task batch, in both languages
and on both tokenizers. Deltas still cost more for SEMAPRAX bubble sort.
The [review](../../../docs/KODO-FIFTH-REVIEW.md) gives the totals.
