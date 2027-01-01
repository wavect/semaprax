# Backend Blockers v1

Audience: compiler integrators and reviewers.

Status: read-only library API for ordinary native C and Core Wasm. No command
selects it. The focused gate is `tests/wasm/backend_blockers.rs`.

An ordinary build stops at its first refusal. `semaprax::backend_blockers::explain`
runs the same emitter past a refused declaration and reports each one, with a
call path from the selected entry. It takes a parsed program, the expected
`graph::revision`, an entry ID, a target, an optional Project manifest and a
byte limit. It drops all emitted bytes, writes nothing and starts no process.

| Target | Entry | Emitter |
| --- | --- | --- |
| `Native` | `main` | `codegen::emit_c` |
| `CoreWasm` | `main` | `wasm::emit_module` |
| `CoreWasm` | another function | `wasm::emit_module_with_scalar_exports` |

As in `build`, a refused program is tried again without the unreached `yields`
functions, Rust imports and `StdinReader` uses. `source.compiled` is then
`reached_part`. If that part is admitted, the report still lists the refusals
of what was left out.

## Report

The report is one `semaprax.backend-blockers.v1` JSON object.

- `decision` is `admitted`, `blocked` or `incomplete`. It is `incomplete` when
  the source is admitted but the manifest names a `profile`, because a profile
  has its own emitter, which was not observed.
- `manifest` is null without a manifest. Otherwise it has the `[targets] matrix`
  decision, such as `SPX-J122`. The source is explained in either case.
- `source.blockers` has the refusals of the emitter. A `declaration` blocker has
  the stable ID, its declaration and refusal positions, and the code. `reach` is
  `entry` with a `path`, or `unreached`: the emitters compile every function, so
  an unreached one can refuse the module too.
- A `module` blocker is a refusal of the whole program, such as a resource
  type. It has no path and `reach` is `unknown`.
- `source.omitted` counts blockers beyond the byte limit, and
  `source.unobserved` names the checks that did not run.
- `external_tools` is always `unobserved`. It lists what a native executable
  needs after emission.

A path is a shortest one in the persistent call graph, which includes contracts
and every function that a function value can hold. Equal lengths are decided by
the order of the IDs. Blockers are in order of path length, then ID.

## Errors

No explanation exists for a stale revision (`SPX-G527`), an unknown or generic
entry (`SPX-G404`), a native entry other than `main` (`SPX-B103`), or a limit
below the report without blockers (`SPX-G004`). A program that does not check
returns its ordinary diagnostics. Reports never exceed 1 MiB.

## Limits

- Each declaration has its first refusal only. Repair it and ask again. The
  instances of one generic function count as one declaration.
- For another entry than `main`, the scalar export profile checks every function
  before emission. If it refuses one, the emission checks did not run.
- A module refusal stops the emitter, so declarations behind it are unobserved.
  Some refusals of one function come from such an early stage, for example the
  native prototypes, and have no path.
- A refused closure body has `reach` `unknown` and no path.
- Command, text, data and component profiles, the Web package and the npm, OCI
  and Rust targets have other emitters or further checks. `admitted` says
  nothing about them, nor about a C compiler, linker or host.
- The revision binds the program only. The caller must take the manifest and
  the program from the same authenticated Project.
- In a linked Project program a position has no file name.
- The gate covers `yields` functions, a resource type and the manifest matrix on
  the native, scalar Wasm and aggregate Wasm emitters. It compares with emitted
  C and Wasm, and does not run a C compiler.

## Local build comparison

On macOS arm64, the CLI build of the two-branch fixture without the extra
record refused native emission with `SPX-B116` and Wasm with `SPX-W126`.
Neither refusal created the requested output. Replacing the suspending
expressions with their inputs and removing the corresponding `yields`
annotations produced a native executable and a Web package containing
`app.wasm`. The comparison checks admission and artifact creation.
It does not establish runtime equivalence or availability on other hosts.
