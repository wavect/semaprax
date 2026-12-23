# Contract Lock v1

Status: implemented, opt-in, compiler-local; record invariants wait for Project
support. Evidence: `tests/project/contract_lock_v1.rs`.

Audience: Project authors, reviewers, and agents that must not change contracts
unasked.

A failing check can be made to pass by weakening the contract. Contract Lock v1
is a committed record of a Project's intended contracts, `semaprax.contracts.lock`
beside `semaprax.toml`, and a command that fails when the sources say something
else. A Project without that file behaves exactly as before.

## What it protects, and what it does not

**An agent with write access can still run the update command**, and can edit or
delete the file. The lock grants no authority and stops nobody. It turns a
contract change into a separate diff of a separate file. The actual protection is
the review of that diff: have changes to `semaprax.contracts.lock` approved by
someone who knows the intent, for example with a code-owner rule, and run the
verification in CI from configuration the author of the change cannot edit.

[Protected Law Intent v1](PROTECTED-LAW-INTENT-V1.md) is the stronger boundary:
a host holds the baseline itself and the candidate cannot replace it. It is a
host API over a law set, so it has no file or command this lock could extend.

## Commands

```text
semaprax lock [<dir>|semaprax.toml] --contracts            # print the lock
semaprax lock [<dir>|semaprax.toml] --contracts --write    # create or update it
semaprax lock [<dir>|semaprax.toml] --contracts --verify   # exit 1 on a difference
```

Only `--contracts --write` writes the file. Plain `lock --write` does not touch
it. An update prints `replaced: ...` for every locked contract it changes.

The contracts are not a part of `semaprax.lock` because
[Project Lock v1](PROJECT-LOCK-V1.md) binds exact source bytes: every source
edit makes it stale, and the routine re-lock would accept a changed contract
along with it.

## What is recorded

For every function, class method, and record with contracts and an explicit
`@id` in the sources the manifest lists:

- each `requires`, `ensures`, and record invariant as canonical text;
- parameter names, order, ownership modes, and types, and the result type; for a
  record, the fields its invariants name and their types;
- the identities of the functions its clauses call (for an invariant, by name in
  its module; a method name counts for every class its fields can reach).

Law sources are not recorded; [LawSet v1](LAW-SET-V1.md) owns them.

Projects currently refuse every record that declares invariants, with the
internal `SPX-G173`, so no invariant can reach a lock yet.

`predicates` holds a digest of every Project function those clauses call,
directly or through another function, over its signature, contracts, effects, and
body. This includes functions of a Project dependency. Compiler-owned functions
have no source and are not listed. `without_contracts` lists the other explicit
identities, so a first clause on an existing declaration counts as added.

Where a text names a Project declaration, `resolved` repeats it with
`@"<identity>"` in place of the name. Comparison uses `resolved`, so a clause
that reads the same but now calls another function differs; the message then adds
both `resolved` texts.

## Verification

| Change | Result |
| --- | --- |
| A clause was removed, changed, or added on a locked declaration | fails, with the text before and after |
| A locked declaration disappeared or lost its explicit `@id` | fails, with its locked clauses |
| Parameter names, order, modes or types, the result type, or the type of a field an invariant names changed | fails, with both signatures |
| A function that locked clauses call, directly or indirectly, changed | fails, with both digests and the contracts concerned |
| A new declaration with contracts | reported as a note |
| Contracts without an explicit `@id` | reported as a note: they cannot be locked |
| Formatting, comments, clause order, or a rename that keeps its `@id` | silent |

The comparison is over text and identity, never meaning. `a < b` rewritten as
`b > a` differs, a renamed parameter differs, and so does any edit inside a
called predicate, including a renamed local. If two types a clause can reach have
a member of the same name, renaming either is reported.

Clauses are compared as unordered lists; the clause comparison is the one
[`assurance-diff`](ASSURANCE-POLICY-V1.md#source-bound-contract-delta-evaluate_source_delta)
uses between two files. A difference is not a judgment that a contract got weaker.

## `check` warns

When the file exists, `check` on the Project compares it and prints each
difference as a warning; its exit code and `verified` line stay. With `--json`
the warnings are diagnostic lines on stdout before the status line. A damaged
lock is a warning there too.

`check` does not fail because it answers whether the program is valid, and no
lock takes part in that answer: `semaprax.lock` is verified only by
`lock --verify`. A failing `check` would also make the update command the
shortest way back to a passing one. The gate is `lock --contracts --verify`.
Overlay, editor, batch, and target forms of `check`, and `run`, `test`, and
`build`, do not read the lock.

## File

Indented JSON with one value per line, object keys in byte order, declarations
and predicates sorted by identity, and a final LF. `schema` is
`semaprax.contract-lock.v1`. `digest` is `sha256:<hex>` over the domain
`semaprax.contract-lock.v1` plus NUL, the little-endian `u64` length, and the
compact JSON of `payload`. The digest detects accidental edits; anyone can
recompute it. The file holds at most 4 MiB. It names no compiler version, but a
compiler that prints canonical text differently would report differences.

## Diagnostics

| Code | Meaning |
| --- | --- |
| `SPX-J132` | One difference between the sources and the lock. |
| `SPX-J133` | The lock is not JSON, has another schema version, does not match its digest, or is not canonical. |
| `SPX-J124` | The lock is missing, not a plain file, too large, or not UTF-8. |
| `SPX-J125` | `--write` could not store the file. |

The help of `SPX-J132` names restoring the contract first. Follow it unless the
contract change itself was requested.
