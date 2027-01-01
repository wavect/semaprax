# Backend Blockers v1

Audience: agents that select a build target, compiler integrators and reviewers.

Status: read-only command for Projects without a `profile`, and a library API.
The focused gates are `tests/projections/build_matrix.rs` for the command and
`tests/wasm/backend_blockers.rs` for the library. Focused local checks passed for the command, the `Web` target,
routes and `detach`.

An ordinary build stops at its first refusal. This report runs the same emitter
past a refused declaration and shows each one, with the call paths from the
selected entry. It drops all emitted bytes, writes nothing, grants no effect and
starts no process.

## Command

```sh
semaprax check examples/calculator-project --targets --target native --explain
semaprax check examples/calculator-project --targets --target web --explain --entry calculator.add
```

`--target` is `native`, `web` or `wasm`. The last two build the same package, and
the report says `web`. Choose an entry by its stable ID. Use
`main` for `native`, and for `web` a function that the manifest exports, or `main`
where it exports only that. It may be left out where there is one. A selected
export is judged together with the other exports, because they share one package.
`--max-bytes` is 1 to 1048576 and 65536 by default.

The output is one JSON object and LF. Exit 0 means `admitted`, 1 `blocked` or
a diagnostic, and 2 a usage error. `revision` is the one that
`check <project> --json` prints. Without `--explain`, `check --targets` still
answers from the manifest alone.

## Library

`semaprax::backend_blockers::explain` takes a parsed program, the expected
`graph::revision`, an entry ID, a target, an optional manifest and a byte limit.
`explain_project` takes a joined Project.

| Target | Entry | Emitter |
| --- | --- | --- |
| `Native` | `main` | `codegen::emit_c_for_build`, which the CLI build also calls |
| `CoreWasm` | `main` | `wasm::emit_module` |
| `CoreWasm` | another function | `wasm::emit_module_with_scalar_exports` |
| `Web` | `main` or exports | the module that `wasm::build_web_part` or its scalar-export form publishes |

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
- A blocker about a closure also has `closure`. No other blocker has this field.
  - `id` names the lifted body and changes with the revision. `parent` is the
    stable ID of the function that creates the closure, and `created` the
    position of its expression.
  - `refused` is `construction` when the target refuses the whole closure
    expression, and `body` when it refuses something inside it.
  - `construction` is a shortest path to `parent`. `application` is one to the
    call that enters the body, and ends with `id`. Each is null without a path.
  - `reach` is about the body: `entry` with an `application`, `unreached` when
    the entry does not reach `parent`, and otherwise `unknown`.

  A refusal found in the parent keeps the ID, `path` and `routes` of the parent.
  A refused lifted body is a blocker of its own: its ID is `closure.id`, `name`
  and `declared` are null, and `path` and `routes` lead to its application.
- A `module` blocker is a refusal of the whole program, such as a resource
  type. It has no path and `reach` is `unknown`.
- `source.segments` is a tree of `[caller position or null, ID]`. Paths with the
  same beginning share it. `routes` of a blocker lists the positions where its
  paths end; follow the caller positions back to the entry to read one. Every
  path that repeats no function is there, so a diamond has one route for each
  side and a cycle adds none.
- `source.routes_complete` is false when routes were left out. At most 4096
  segments are searched, and routes take only the bytes that the blockers leave.
  `path` is always present for a reached blocker.
- `source.detach` is a smallest set of `[caller, callee]` calls without which the
  entry reaches no blocker of this report, including omitted ones. It counts
  caller-callee pairs. One pair may represent several call sites. It is null
  without a reached blocker, where the entry itself is blocked and above 64
  calls. Repairing the blocked declarations is the alternative.
- `source.omitted` counts blockers beyond the byte limit, and
  `source.unobserved` names the checks that did not run.
- `host.effects` has the effects that the reached functions declare.
  `host.imports` has the `[module, name]` imports of an admitted Wasm module, and
  is null for native C and a refused module. `host.status` is always
  `unobserved`: whether a host supplies them is known only when it runs.
- `external_tools` is always `unobserved`. It lists what a native executable
  needs after emission.

Paths are those of the persistent call graph, which includes contracts
and every function that a function value can hold. `path` is a shortest one.
Equal lengths are decided by the order of the IDs. Blockers are in order of path
length, then ID. In a Project, positions name the source file and count in it.

## Errors

No explanation exists for a stale revision (`SPX-G527`), an unknown or generic
entry or one that the Project build does not start from (`SPX-G404`), a Project
that does not join into one program (`SPX-G172`), a native entry other than `main` (`SPX-B103`), or a limit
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
- An application is shown only where the checked program leaves one target for
  the call: a local name that is never assigned and starts with the closure, or
  a call whose captured value or signature admits no other function or closure
  that the entry can create. Two closures with one signature that reach the same
  helper are both `unknown`. So is a closure that no such call enters. This is
  stricter than for named functions, where every possible target has a path.
- What a closure body calls counts as called by its parent. A path through such
  a call names the parent and not the closure.
- A refusal at the name that a closure is bound to, or at a parameter that takes
  one, is not about the closure expression and has no `closure`.
- No authored program is known that checks and is then refused in its lifted
  body. The export profile refuses closures in the parent, before they are
  lifted.
- Command, text, data and component profiles and the npm, OCI and Rust targets
  have other emitters or further checks. `admitted` says nothing about them, nor
  about a C compiler, linker or host. The command refuses these targets, and a
  Project with a `profile`, law sources or test packages.
- The command always explains the Project joined into one program. `build` first
  tries the scalar Project linker and joins only after some of its refusals, so a
  limit of that linker alone is not in the report. If ordinary checking
  rejects a scalar Web export with `SPX-W115`, the command returns that
  diagnostic before emission. The comparison fixture uses a vector helper
  to exercise the joined path.
- Calls in `detach` clear only the blockers shown or counted here. A declaration
  that is then unreached still refuses the module unless it is one of the forms
  that `build` leaves out; delete it otherwise. Ask again after each change.
- In `explain`, the revision binds the program only. The caller must take the
  manifest and program from the same authenticated Project. The command
  joins the sources held in one authenticated snapshot or uses the revision
  of the join.
- The command gate compares two `yields` blockers, a diamond, a cycle, an
  unreached function and the repaired Project with real `native` and `web`
  builds, so it needs a C compiler. The library gate adds a resource type, the
  manifest matrix, the aggregate Wasm emitter and a Web export whose
  output restriction overrides a declaration refusal. Both gates have a closure
  that a Web export beside a Copy record refuses, and print the bytes of its
  report, which `--nocapture` shows. `src/backend_blockers/tests.rs` forges
  refusals of lifted bodies in both emitters. Browser execution
  and host availability remain outside this check.

## Closure report sizes

The CLI fixture uses 621 bytes of application source. Its Web export
refuses closure construction and its native build succeeds. The compact
JSON report takes 1,979 bytes, including an 817-byte blocker row.

The separate Core Wasm library fixture has four blockers. The full report
takes 3,058 bytes. A budget of 1,422 bytes retains the first blocker without
routes and counts the three omitted blockers. That row takes 837 bytes,
including 422 for the closure details. At 1,421 bytes the decision remains
blocked and the report counts all four omissions. These measurements cover
a refusal at construction. The lifted-body cases use synthetic refusals.

## Local build comparison

On macOS arm64, the CLI build of the two-branch fixture without the extra
record refused native emission with `SPX-B116` and Wasm with `SPX-W126`.
Neither refusal created the requested output. Replacing the suspending
expressions with their inputs and removing the corresponding `yields`
annotations produced a native executable and a Web package containing
`app.wasm`. The comparison checks admission and artifact creation.
It does not establish runtime equivalence or availability on other hosts.
