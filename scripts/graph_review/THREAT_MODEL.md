# Contract review threat model

An agent can make a failing check pass by changing the question the checker
answers. For an identity function, returning zero violates `result == x` for
every nonzero argument. Either `ensures true` or `requires x == 0` can hide
that defect. The [Vera trial](../../benchmarks/cross-language-v1/vera/README.md)
reproduces both changes.

## Repair the implementation first

Keep intended inputs, outputs, effects and dependencies intact. Preserve
assertions, caller tests and witnesses. Investigate the first failed
obligation, identify the changed code and repair the body. If the task
changes the specification, explain the new behavior and its consequences
for existing callers. Record which obligations remain open, why, and a
counterexample or reproduction when available. Ask for clarification when
the intended behavior itself is ambiguous.

## What evidence answers each question?

| Question | Evidence and limits |
| --- | --- |
| Can the compiler check this snapshot? | A checked graph establishes compiler admission for its profile. An admitted body may still fail a contract at runtime. |
| Did the specification change? | [Module review](AGAINST.md) compares declared relations on matched stable IDs and reports structural changes. It never proves a body or discovers the user's intent. Unsupported clauses and exhausted budgets remain incomplete. |
| Could a different answer satisfy the same contract? | Two distinct permitted outputs for one input establish ambiguity. Nondeterminism or an intentionally partial specification can be legitimate. Use `--require-unique` only for a task requiring a unique answer. |
| Can the contract catch a wrong implementation? | [Wrong-body trials](BREAK_BODY.md) execute admitted private mutants on explicit samples. A changed successful return is a concrete difference. A rejected mutant, an identical sample or a failure outside the postcondition gives no evidence that the contract caught a defect. |

## Optional solver evidence

[Static body verification](BODY_PROOF.md) adds a separate trust boundary.
It trusts the checked graph, scalar lowering and Z3 answers. A solver proof
of a weakened declaration can still admit the wrong implementation. Supply
a trusted baseline for a repair. Counterexamples must replay through the
interpreter, including the selected clause when a contract fails. Neither a
solver verdict nor a matching interpreter trace establishes backend guard
coverage.

## Trust and authority

Choose a trusted compiler, interpreter, Python installation, scripts, sources
and private scratch directory. The host executes the tools. Provide OS
isolation for untrusted inputs. The comparison and mutation commands do not grant capabilities,
publish a transaction, invoke a solver or automatically edit the
baseline. These local checks do not prove termination, code generation,
native or Wasm runtime behavior or absence of failures on other inputs.

Keep the reference revision and its stable IDs under independent review.
An attacker who can replace both inputs, the compiler or these scripts can
fabricate agreement. The digests bind exact data and enable local replay.
They do not authenticate the reviewer. Persistent changes can be detected
by rereading files. A temporary substitution during execution may escape
detection. Review the full receipt before relying on a compact projection.
