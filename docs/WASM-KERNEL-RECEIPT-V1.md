# Wasm Kernel Receipt v1

`semaprax build <file> --target wasm --certify` writes `app.wasm.receipt.json`
beside the module. The receipt is a claim. [certificate.py](../proofs/kernel-stack/codec/certificate.py)
checks it with Lean, without the compiler. This page states the two formats, what a
successful check proves, and what the reader must trust. The
[codec README](../proofs/kernel-stack/codec/README.md#check-a-module-without-the-compiler)
has the commands.

## Receipt

One JSON object on one line, schema `semaprax.wasm-kernel-receipt.v1`, with exactly
these fields. A duplicate, missing or additional field is refused.

| Field | Content |
| --- | --- |
| `schema` | `semaprax.wasm-kernel-receipt.v1` |
| `module` | `sha256` (64 hexadecimal digits) and `bytes` (length) of the Wasm file |
| `exports` | One row for each export, in the order of the export section |
| `source` | The canonical source text, as `semaprax fmt` writes it |
| `graph` | The semantic graph of that source |

A row is `{"name", "status": "claimed"}` or `{"name", "status": "uncertified",
"reason"}`. The build runs no proof, so it never writes `certified`.

The receipt holds data only. The checker writes the Lean text. Names must match
`[a-zA-Z0-9_.-]+` before they reach it, all other values become numbers, and Lean
compares the functions read from the graph with the source text and the file.

## Report

One JSON object on one line on standard output, schema
`semaprax.wasm-kernel-verification.v2`.

| Field | Content |
| --- | --- |
| `module` | As in the receipt, compared with the file |
| `source` | `sha256` of the source text; `compared` is `matches` with `--source`, else `not compared` |
| `claim` | What is proved and assumed, in words, or `null` if no proof ran |
| `lean` | `version`; `library`, the SHA-256 of the Lean library in use; `axioms`; `replayed`; or `null` |
| `exports` | `{"name", "status": "certified"}`, or `uncertified` with a `reason` |

| Exit | Meaning |
| ---: | --- |
| 0 | Every export is `certified` |
| 3 | The receipt fits the module, but an export is `uncertified` |
| 1 | Refused: another module, a changed receipt, or a proof that fails. Standard output is empty |

## What `certified` proves

For a file whose one export is the entry, Lean checks these theorems about the
literal bytes of the file and of the source:

| Theorem | Statement |
| --- | --- |
| `printed` | The functions render to exactly the source text of the receipt |
| `exactFile` | The same functions compile to exactly the bytes of the file |
| `automatic` | `main()` has a source result. From each sufficient fuel on, and at every incoming call depth, the run of those bytes ends with that value or failure code |

Failure codes are those of checked arithmetic (overflow, division and remainder by
zero) and of a false `requires` or `ensures` clause. A function has `i64` and `bool`
values, no effects, no recursion and at most 255 nested calls.

## Trusted base

- The Lean 4.34.0 kernel, with at most the axioms `propext`, `Classical.choice` and
  `Quot.sound`. Another axiom is refused. With `--replay`, `leanchecker` of the same
  release gives every declaration to the kernel again, in an empty environment and
  without the elaborator. It is the same kernel, not a second one.
- `certificate.py` and the modules that it imports: that they put the bytes of the
  file and of the source into the theorems. Python and SHA-256.
- The definitions that the theorems use: the
  [source semantics](../proofs/kernel0-lean/Kernel0.lean), the
  [renderer](../proofs/kernel-stack/Render.lean), the
  [decoder](../proofs/kernel-stack/core/Decode.lean) and the
  [machine](../proofs/kernel-stack/core/Machine.lean).
- The host: its seven imports do what the
  [host model](../proofs/wasm-arithmetic/Host.lean) says, and the engine runs the file
  as the machine model says, with enough memory and stack.

Not in the base: the SEMAPRAX compiler, the graph, the receipt, Node.

## Not claimed

- That the source in the receipt is the one that you mean. `--source FILE` compares
  the two texts and refuses a difference.
- Anything about an `uncertified` export.
- Who built the file, or that a build can be repeated.
