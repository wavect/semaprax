# Wasm Kernel Receipt v1

`semaprax build <file> --target wasm --certify` writes `app.wasm.receipt.json`
beside the module. The receipt is a claim. [certificate.py](../proofs/kernel-stack/codec/certificate.py)
checks it with Lean, without the compiler. This page states the two formats, what a
successful check proves, and what the reader must trust. The
[codec README](../proofs/kernel-stack/codec/README.md#check-a-module-without-the-compiler)
has the commands. `semaprax certificate explain app.wasm` shows the claim beside a
module without a proof, and `semaprax certificate verify app.wasm --checker
certificate.py --lean LEAN --scratch DIR` starts that checker. The compiler adds
nothing to its verdict.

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
"reason"}`. The build runs no proof, so it never writes `certified`. The checker
decides for itself: it can certify a row that the compiler left `uncertified`, and the
reverse. `semaprax_main` is the function `main`. `spx_scalar_` and hexadecimal digits
name the function whose identity has these UTF-8 bytes.

The receipt holds data only. The checker writes the Lean text. Names must match
`[a-zA-Z0-9_.-]+` before they reach it, all other values become numbers, and Lean
compares the functions read from the graph with the source text and the file.

## Report

One JSON object on one line on standard output, schema
`semaprax.wasm-kernel-verification.v3`.

| Field | Content |
| --- | --- |
| `module` | As in the receipt, compared with the file |
| `source` | `sha256` of the source text; `compared` is `matches` with `--source`, else `not compared` |
| `claim` | What is proved and assumed, in words, or `null` if no proof ran |
| `lean` | `version`; `library`, the SHA-256 of the Lean library in use; `axioms`; `replayed`; or `null` |
| `exports` | `{"name", "status": "certified"}`, or `uncertified` with a `reason` |

If the proof is about single exports, a certified row has three more fields:
`function`, the identity; `calls`, the identities of all functions that it can reach;
and `host`, the host functions that these can call.

| Exit | Meaning |
| ---: | --- |
| 0 | Every export is `certified` |
| 3 | The receipt fits the module, but an export is `uncertified` |
| 1 | Refused: another module, a changed receipt, or a proof that fails. Standard output is empty |

## What `certified` proves

### The whole file

If the entry is the only export and every function is in the profile, Lean checks
these theorems about the literal bytes of the file and of the source:

| Theorem | Statement |
| --- | --- |
| `printed` | The functions render to exactly the source text of the receipt |
| `exactFile` | The same functions compile to exactly the bytes of the file |
| `automatic` | `main()` has a source result. From each sufficient fuel on, and at every incoming call depth, the run of those bytes ends with that value or failure code |

Failure codes are those of checked arithmetic (overflow, division and remainder by
zero) and of a false `requires` or `ensures` clause. A function has `i64` and `bool`
values, no effects, no recursion and at most 255 nested calls.

### Single exports

Any other file has a theorem for each export whose function, and all that it calls,
are in the profile ([Entries.lean](../proofs/kernel-stack/codec/Entries.lean)):

| Theorem | Statement |
| --- | --- |
| `functions` | The code of each certified function in the file is what the function compiles to, and it calls certified functions and host imports only, also in a branch that is not taken |
| `printed` | The declaration of each certified function stands in the source text of the receipt as whole lines, and no other line declares a function of that name |
| `exported0`, `exported1`, … | `Computes`, for each certified export |

`Computes` says, for every list of machine words of the parameter types: the call of
that export ends, at every incoming call depth, and from each sufficient fuel on. If
each word for a `bool` is 0 or 1, it ends with the value or failure code of the source
call with these arguments. Otherwise it ends with a trap.

What this needs from the rest of the file, and where it comes from:

| Needed | Status |
| --- | --- |
| No uncertified function is reached | Proved (`functions`). A body that the decoder does not read also has no outcome in the model, so a run that reached one would contradict `Computes` |
| Nothing runs before the call, and there is no memory, table or additional global to change | Proved: a file with a start function, memory, table, element, data or custom section, other imports or other globals is refused |
| The call depth that other code left behind | Proved: the export resets it, and the theorem holds for every depth |
| The engine accepts the file | Assumed. The types inside uncertified functions are not checked |
| No host function calls an export before it returns | Assumed |

The other source text is not proved to be a valid program. A changed byte in an
uncertified function is refused by the digest. With a receipt for the changed module,
the certified exports are certified again, because nothing is said about that function.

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
  [machine](../proofs/kernel-stack/core/Machine.lean). For single exports also `scan`,
  `callExport`, `Computes` and `excerpt` in
  [Entries.lean](../proofs/kernel-stack/codec/Entries.lean).
- The host: its seven imports do what the
  [host model](../proofs/wasm-arithmetic/Host.lean) says, and the engine runs the file
  as the machine model says, with enough memory and stack.

Not in the base: the SEMAPRAX compiler, the graph, the receipt, Node.

## Not claimed

- That the source in the receipt is the one that you mean. `--source FILE` compares
  the two texts and refuses a difference.
- Anything about an `uncertified` export.
- Who built the file, or that a build can be repeated.
