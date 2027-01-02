# Call Depth Sites v1

Audience: compiler integrators and reviewers.

Status: opt-in library API for native C and Core Wasm. No command or package
selects it. The focused gate is `tests/useful_data/call_depth_site.rs`.

Every engine refuses a call at the 256-frame limit. The interpreter also
[names the refused declaration](INTERPRETER-V1.md). `semaprax::depth_site`
gives native C and Core Wasm the same answer. Its functions mirror the ordinary
emitters and return the artifact with a `DepthSites` table:

| Function | Ordinary emitter |
| --- | --- |
| `depth_site::emit_hir_c` | `codegen::emit_hir_c` |
| `depth_site::emit_resolved_module` | `wasm::emit_resolved_module` |
| `depth_site::emit_resolved_module_with_scalar_exports` | `wasm::emit_resolved_module_with_scalar_exports` |

The ordinary emitters do not change their bytes.

## What is recorded

The site is the declaration that was denied entry, even through wrappers. It is
not the caller or the call expression. A `DepthSite` has the stable ID, the
name, and the declaration's line and column. Its text equals the interpreter's
line, which escapes control characters and cuts each field after 512
characters. All of it is known at compile time. No argument, result or other
input value is recorded.

**Native C.** The refused call attaches a detail to its own status token.
`spx_status_resolve_detail` gives `failure_kind` `call_depth`, the stable ID in
`failure_function`, and the rendered line in `failure_expression`. A later call
has another token, so nothing needs a reset. The entry wrapper prints the line
on standard error after its usual text.

**Core Wasm.** The module exports one mutable `i32` global,
`spx_call_depth_site`. Zero means no refusal. Another value is the one-based
ordinal for `DepthSites::get` of the table returned with these bytes. Ordinals
of two artifacts are unrelated. Each call of an export of these functions sets
the global to zero first. Read it after the call ends with wire status 18 and
before the next call.

## What does not change

The status domain and code, exit code 73, wire status 18, the limit, frame
units, sticky failure selection, cleanup and result publication are those of
the ordinary artifact. A module with sites has one more global and export.

## Limits

- The site inventory admits at most 4,096 declarations and 512 UTF-8 bytes per ID
  or name; exceeding either bound refuses emission. Nested recording is refused.
- `build`, Web and npm packages, Project targets and command profiles do not
  offer sites. The generated JavaScript does not read the global. A host that
  calls the module itself must keep the table.
- Core Wasm with owned-resource adapters or data-export wrappers is refused
  with `SPX-W115`; their early boundary exits do not reset the site.
- In the aggregate Wasm emitter, a frame without room on the shadow stack has
  the call-depth status too, and names its declaration. The interpreter has no
  such stack and can refuse a different call there.
- The interpreter can also stop early on a small host stack. Compiled code has
  no such check, so the two can name different calls.
- The gate covers nested, branching and repeated refusals of scalar functions
  in both Wasm emitters and in native C. It does not cover scoped native
  workers, generic instances, lists or functions with a large frame.
