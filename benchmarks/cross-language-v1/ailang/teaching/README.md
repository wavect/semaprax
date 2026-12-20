# Local teaching-context measurement

This measures the exact bytes returned by one explicitly selected pair of
already-built tools. AILANG must report v1.1.0. Its `prompt --source embedded`
and `prompt --source embedded --compact` outputs are measured separately;
`prompt --version-active`, the first three output lines, full output digests,
and binary digest identify the observed material. Compact selection can fall
back to a different prompt version, so the active version is not asserted to
identify the compact text.

For SEMAPRAX, the same binary supplies `help language all`, the complete
`Habits from other languages: diagnostic examples` section context receipt,
and the `SPX-P220` diagnostic lesson receipt. The negative source is selected
from the embedded guide, held on SSD, actually checked for the exact error, and
bound to the freshly rechecked lesson. Section and lesson are measured as
complete JSON wires, including metadata and source examples; the guide and
AILANG prompts are plain text. The receipt also records the source's cost as an
input, not as a response. These payloads differ in scope, content and wire
format. Counts do not establish model accuracy, performance, billing or
semantic equivalence. Examples are illustrative, not source-specific repairs.

The compact section receipt retains the exact complete section once and keeps
each checked example's heading, ordinal, expected diagnostic and source digest
without repeating its source in the row. The measurement freshly checks both
representations, re-extracts examples from the retained section and requires
all row metadata and other receipt fields to match the full representation.
It measures both complete JSON wires and replays each exact receipt. The
compact projection is selected with `context.py --section ... --compact`;
it is not available for diagnostic-source requests.

The measurement repeats every output and all live contexts, checks source,
compiler and helper hashes again, and records the local tokenizer package
version and vocabulary fingerprints. It uses the repository's pinned,
offline `cl100k_base` and `o200k_base` helpers; tiktoken 0.12.0 and both
assets must already be installed and cached. The hashes bind observed bytes,
not the provenance of either executable. The tokenizer cache must be configured
on the SSD; the script never downloads assets. Filesystem edit-and-restore
races are outside the measurement.

Run the controls and a live measurement serially with an SSD scratch directory:

```sh
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/teaching -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/teaching/measure.py --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_SCRATCH" > "$SSD_SCRATCH/teaching-local.json"
python3 -I -B benchmarks/cross-language-v1/ailang/teaching/measure.py --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_SCRATCH" --verify "$SSD_SCRATCH/teaching-local.json" > "$SSD_SCRATCH/teaching-replay.json"
```

Use a Python interpreter with the pinned tokenizer package available. The
verification recomputes the entire live measurement and refuses unless every
receipt byte matches; it does not trust or execute paths from the receipt.
Review the local result before copying it into the repository as evidence tied
to the measured binary pair and revision.
