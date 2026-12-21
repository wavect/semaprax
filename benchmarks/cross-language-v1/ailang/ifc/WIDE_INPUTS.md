# Wide structured inputs and outputs

This experiment uses the [wide policy reviewer](../../../../scripts/graph_review/LINKED-WIDE.md)
with a 64-field input record and a 64-field return record. Each output
depends on its corresponding input for control and the next input for
data, wrapping at 63. Every source carries the same secret label.
Even-numbered sinks allow it only as data. Odd-numbered sinks allow
it only as control.

For each of 64 sinks the driver runs four independent 16-source
queries. It checks all 4,096 positions, including absent routes,
and compares findings, multiplicities and traversal metadata with
the four shared sweeps. It also checks the expected pattern directly,
including the edges crossing partitions. Both full and compact output
are replayed against a second adapter snapshot.

Use an existing checked adapter and locally cached tiktoken encodings.
Choose an absolute private scratch directory.

```sh
python3 -I -B benchmarks/cross-language-v1/ailang/ifc/wide_inputs.py \
  --adapter /absolute/path/to/checked-adapter \
  --scratch /absolute/path/to/private-scratch
```

The report records policy and response bytes, token counts, work,
steps and shape work. All counts describe this local analysis.
They do not measure runtime or establish general noninterference.
