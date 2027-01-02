# Increment a counter from two workers

[The checked program](counter.spx) asks to replace the value of the byte
key `counter` if it still matches a snapshot. Both workers can read zero.
Only one can replace zero with one. The other sees a conflict, reads one
and asks to replace it with two.

[The Rust driver](driver.rs) runs this program through the interpreter's
sequential channel. Give each worker a separate session from the same
`SharedStore` and pass the initial read to `increment_from`. The host
keeps the store handle, which can create grants and inject faults.

```rust
use semaprax::shared_state::SharedStore;

let store = SharedStore::new(1, 1)?;
let mut worker = store.grant(driver::KEY, true, true, 4)?;
let snapshot = worker.read(driver::KEY)?;
let (settlement, attempts) = driver::increment_from(&mut worker, &program, snapshot, 1)?;
```

Here `program` is the resolved result of checking `counter.spx`.
The [executable integration example](../../tests/agent_runtime_v1/shared_counter.rs)
loads it and starts two workers. Run the example and the underlying store
tests from the repository root with

```sh
cargo test --locked -p semaprax --test agent_runtime_v1 -- shared_counter:: shared_store:: --test-threads=1
```

## Deciding whether to retry

The `Publication` variant comes from the store. A checked program can
inspect it and return its own result. The SDK keeps both in `Settlement`.
An outer refusal means the request could not publish. If the program
fails after publication, inspect the retained publication decision.

| Store decision | Example result | Driver action |
| --- | --- | --- |
| Applied | 0 | Finish |
| Conflict | 1 | Read a fresh snapshot and retry only if both results agree and the retry allowance remains |
| NotPublished | 2 | Stop with a known failure before publication |
| Uncertain | 3 | Stop and reconcile separately, even if the program failed during resumption |

The example accepts a missing counter or a one-byte unsigned value below
255. It refuses to interpret an empty, multi-byte or saturated value as
zero. The general store accepts arbitrary bytes including empty values.
A missing expectation must have `present = false` and empty expected
bytes. An empty value has `present = true` and empty expected bytes.

## Scope and limits

- A session grants one exact 1–128 byte key and a finite operation count.
  Reads need read permission. Replacement also needs write permission
  because a match reveals information. Denial discloses no stored bytes.
- Each admitted read or replacement costs one operation, including
  conflicts, size refusals and publication failures. A store holds up to
  4,096 keys with up to 1,024 bytes per value. Its operator may choose
  smaller ceilings. New keys in a full store return `NotPublished`.
- One mutex protects comparison and publication across sessions and
  clones of the same store. Comparison uses the current bytes. A value
  changed and then restored can match again. Include a version in the
  bytes if the application must detect intervening changes.
- This is volatile, single-process state. Separate stores, other processes,
  external writers and crash recovery are outside the guarantee. The
  `AfterPublish` test fault deliberately commits before losing the
  acknowledgement. It demonstrates why automatic retry is unsafe.
- Only the Rust host driving the checked interpreter channel implements
  this binding. No native C11, Wasm, file or network provider is registered.
  Ordinary `main` is inert. Building the file grants no access to the store.
