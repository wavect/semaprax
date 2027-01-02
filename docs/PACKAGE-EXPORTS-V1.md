# Package exports v1

Status: local focused checks as described below.

Nine [package export checks](#focused-check) passed locally, including
an import refusal when a provider narrowed its exports after a cache hit.
The compiler's Rust API stores session protocols in a boxed slice. The
program header retains its previous size on the measured host.

Audience: package authors who keep helpers with a stable `@id` out of the
interface that other packages can import.

**Private does not mean secret.** A consumer vendors the whole canonical
source and can read every private declaration in it. The declaration controls
what a consumer can import, not what it can see.

## Declare the interface

Write one block after the imports and `permit`:

```text
module acme.codec;

export v1 {
    function "acme.codec.wrap";
    type "acme.codec.token";
    effects {}
}
```

- `function`, `type` and `protocol` name the written `@id` of a declaration in
  this module. At most 1,024 identities, each once.
- `effects` is required. Write `effects {}` for a pure interface.
- The formatter sorts the entries.

The compiler refuses the provider with `SPX-J150` when:

- an identity is unknown, repeated or of another kind;
- a public signature, field, case, parent or method shows a private type of
  this module;
- a public function uses an effect outside `effects`, or `effects` names one
  outside the module's `permit`. Exported functions with symbolic
  `callback.NAME` effects are refused until their concrete effects can be
  bounded by the ceiling.

`effects` is a ceiling on the provider. It grants nothing: the consumer still
permits and the operator still grants each effect.

## Import from another package

An import of an undeclared function, type or protocol fails with `SPX-J149`.
A type's constructor, cases and methods come with the type, so a private type
hides them too. An alias does not change the answer, because the check uses
the identity. The rule applies to ordinary and joined Project linking,
in-memory candidates and package source capsules.

Private declarations remain callable inside their package. A public generic
function can call a private generic one, which is instantiated for the
consumer as before.

A package without the block keeps every written identity importable. Modules
of one Project also see each other whole.

## Authentication

The block is part of the canonical source. The package report, Subject v3,
v4, [v5](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v5-locked-producers) or [v6](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v6-nested-producers), the Project lock and the registry already bind that source by digest, so
no envelope schema changed. An edited block fails subject verification. A
valid subject with other exports has another digest and fails
`lock --verify`.

## What the tools report

| Tool | Result |
| --- | --- |
| `package inspect` | `interface` for each package. With `--provider`, `exports` lists public declarations and `private` the other identities |
| `package impact` | `changes` covers public declarations. `private_declaration_changes` names the others. A changed effect ceiling needs review |
| Interface diff | Compares public declarations and counts private ones |
| Editor hover | Says whether a declaration is public or private to its package |
| Lean proof coverage | `package_interface` splits covered and unsupported functions into public and private |

## Limits

- The block is not the Web ABI. `[exports] web` in the manifest is separate
  and neither implies the other.
- `package impact` compares private signatures and contracts, not bodies. A
  changed private body can change public behavior.
- Only Lean coverage is split. SMT and image coverage still describe the whole
  implementation.
- The semantic graph has no separate field for the block.
- An opaque public type is not supported: a public record shows its fields, so
  their types must be public.

## Focused check

```sh
cargo test --locked -p semaprax --test project package_exports
```
