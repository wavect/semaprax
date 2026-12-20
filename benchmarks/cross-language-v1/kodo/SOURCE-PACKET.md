# Source packet experiment

This opt-in experiment encodes ordered named UTF-8 sources in a bounded JSON
packet. The decoder reconstructs exact bytes, checks one digest over the ordered
names and sources, and rejects malformed or altered packets. The compact row
stores a recognized module and main wrapper once in the decoder. Other files
use a raw row and preserve all text. Source outside the wrapper is opaque to the
packet, including comments and whitespace. The packet does not check program
semantics or grant authority.

Run the focused checks from this directory with `python3 -I -B -m unittest
discover -s . -p test_source_packet.py`. With the pinned tiktoken installation
and vocabularies cached, run `python3 -I -B measure_source.py --compiler "$SPX"`.
The script measures the complete wire, final LF, SHA-256 and the actual
fixture-independent decoder key. Fresh totals charge a key for each file.
Batch totals use one key and one packet. The raw baseline uses the same hash
and JSON framing with its own shorter decoder description. Each decoded source
must match its original bytes and reproduce both `fmt --check` and the exact
compiler graph. Results depend on source shape and tokenization. Measurements
do not establish cost, accuracy, semantic correctness or model behavior.

The Python API accepts a list of name and bytes tuples. No receiver path
is chosen and no file is written. Store or apply bytes only through your
normal checked workflow. The digest detects inconsistent content and cannot
authenticate an author. From this directory, the following snippet compares
a two-file batch with the same files sent in raw rows.

```python
from pathlib import Path
from source_packet import pack, unpack

files = [(path.name, path.read_bytes()) for path in (Path("v001.spx"), Path("v002.spx"))]
wire = pack(files)
assert unpack(wire) == files
print(len(wire), len(pack(files, raw_only=True)))
```

The [local receipt](local-source.json) includes raw source, raw packet,
templated packet and the two decoder descriptions counted under both
encodings. The source wire is most useful when an installed client already
knows the decoder or several files share it. For isolated requests where
the key must be taught from scratch, the raw packet is cheaper.
