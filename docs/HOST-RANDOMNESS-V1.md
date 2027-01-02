# Host Randomness v1

Status: local focused checks. Browser and hosted CI coverage remain unverified.

Audience: application authors, embedders, compiler contributors and reviewers.

Eight focused checks passed locally, including the Rust host, the Unix CLI
and a Web package running in Node. Browser and hosted CI runs remain
unverified. The Rust `execute_granted_source_command` function now takes
an optional randomness budget after the environment. Pass `None` to deny it.

A command-line program can draw bounded random bytes and version 4 UUIDs from
its host. The module permits it, and the host grants a byte budget. Neither
implies the other.

```semaprax
module app.identifier;

permit { process.stdout.write, random.read }

@id("app.identifier.main")
fn main() -> i64
    uses { process.stdout.write, random.read }
{
    let id = host_uuid_v4();
    println(string_from_utf8(bytes_as_slice(id)));
    0
}
```

```text
semaprax run identifier.spx --allow-random 16
```

## Operations

| Operation | Identity | Result | Budget |
| --- | --- | --- | --- |
| `host_random_bytes(count: usize) -> Bytes` | `core.host.random-bytes` | exactly `count` bytes, 1 to 4,096 | `count` |
| `host_uuid_v4() -> Bytes` | `core.host.uuid-v4` | 36 lowercase ASCII bytes, [RFC 9562](https://www.rfc-editor.org/rfc/rfc9562#section-5.4) version 4 | 16 |

Both need the effect `random.read`. A failure ends the run with a status of the
domain `semaprax.host-random.v1`:

| Code | Meaning | Charged |
| --- | --- | --- |
| 1 | `count` is 0 or above 4,096 | no |
| 2 | the budget has fewer bytes left than the call needs | no |
| 3 | the source failed | yes |

The source is asked only after the size and budget checks. A failed call never
returns a shorter result and never falls back to a seed or a clock. A program
cannot catch the status.

## Grants

A budget is 1 to 65,536 bytes. Without a grant, a program that permits
`random.read` is refused before `main` starts.

- **Command line.** `--allow-random BYTES` grants the operating system's source
  for one run, through the `getrandom` crate. It works on Unix, without
  `--native`.
- **Rust.** `hosted_interpreter::HostRandom::system(budget)` uses the operating
  system. `HostRandom::new(provider, budget)` takes a `RandomProvider`, whose
  `fill` writes the whole buffer or returns `RandomUnavailable`. Pass the grant
  to `execute_random_source_command`, or to `execute_granted_source_command`
  along with other grants. Runs that share a `HostRandom` share its budget.
- **Web.** `instantiate` and `instantiateBytes` take
  `random: { maxBytes, fill }`. Without `fill` the source is
  `crypto.getRandomValues`. A `fill` is synchronous, fills the `Uint8Array` it
  is given and returns nothing; a throw or a promise is code 3. The budget
  belongs to the instance, so a second `semaprax_main` does not renew it.

```js
const { instance, output } = await instantiateBytes(bytes, {
  random: { maxBytes: 64 },
});
```

The generated `index.html` grants nothing, so the page of such a program
reports the missing option until the embedder supplies it.

## Graph and manifest

In the semantic graph a call is a `host_command_call` whose `operation` is the
identity above, and its function carries `random.read`. The
[capability manifest](CAPABILITY-MANIFEST-V1.md#language-effects-and-targets)
lists the effect as host-bound on the interpreter and Wasm, and unsupported in
native C11.

## Reports

Effect traces note the operation and the requested size. Statuses, diagnostics
and the `Debug` text of a grant hold no drawn bytes and no detail of a provider
failure. What the program itself prints is its own output. `semaprax run` does
not repeat a run with this grant to measure its steps.

## Limits

These are refused before execution:

- native C11, including `run --native` and built programs (`SPX-B103`);
- Project command profiles (`SPX-W114`);
- declared inputs of `semaprax test`;
- hosted policies, budgets, recording and replay;
- calls in a `while` body, and calls there of functions that use `random.read`.

[`std.random`](../std/random/README.md) is separate: it is a seeded,
deterministic generator and never reads this source.

## Nonclaims

The operations do not promise secret storage, zeroization or constant-time
handling. A UUID is an identifier, not a credential. The quality of the bytes is
that of the source, and a custom provider can return anything.

## Evidence

`tests/language/host_randomness.rs` uses a controlled provider for exact results,
denial, sizes, exhaustion and provider failure, in Rust and in Node:

```text
cargo test --locked --test language host_randomness
```
