# Rename a project function from an editor

Status: Editor guide.

Audience: editor and language server developers.

Start the [language server with a host-selected manifest](EDITOR-PROJECT-LSP.md).
Advertise `workspace.workspaceEdit.documentChanges` during initialization
to receive versioned workspace edits. Clients supporting a preview can
also advertise `textDocument.rename.prepareSupport`.

```json
{
  "capabilities": {
    "workspace": {"workspaceEdit": {"documentChanges": true}},
    "textDocument": {"rename": {"prepareSupport": true}}
  }
}
```

By default, open every file the edit will touch. Other project files can
stay closed. To opt in to edits for closed members, set
`initializationOptions.semaprax.closedFileRename` to `true` and advertise
`documentChanges`. The initiating document must still be open. The server
authenticates the compiler disk snapshot before and after planning.
Closed members have a null version, including in conflict locations.
Clients must ensure those disk bytes remain unchanged before applying
the edit. The server does not write files.

Use `textDocument/prepareRename` with the URI and position of a function
name, call or import alias. A successful answer supplies the exact range
and existing spelling as `placeholder`. Then send `textDocument/rename`
at the same position with `newName`. Each request independently checks
the current project and accepted buffers.

## Predict which spellings change

In the [calculator project](../examples/calculator-project/semaprax.toml),
open `src/core.spx`, `src/app.spx` and `src/tests.spx`. Rename the
declaration of `add` to `increase`. The provider declaration, both
`as add` aliases and their calls change. All three
`@id("calculator.add")` literals keep their spelling.

A deliberate local alias has its own scope. If the app imports
`as plus` and calls `plus(…)`, renaming `add` at the provider leaves
that app unchanged. Renaming `plus` at its call edits only the app's
alias and its calls. The provider and the tests can remain closed during
that local edit.

| Cursor | Affected code |
| --- | --- |
| Declaration or local call | Provider and consumers using the provider spelling |
| Same-spelling alias or its call | Same set as the provider |
| Distinct alias or its call | That consumer's local alias and direct calls |
| Quoted persistent ID, `main`, comment or unbound text | No rename |

The target is the checked declaration ID. Other functions with identical
spelling remain independent. Direct calls inside contracts are included.
The accepted replacement is a different, nonreserved identifier matching
`[a-z_][a-z_0-9]*`, up to 128 bytes. A local declaration or import
collision in any affected member rejects the whole plan.

## Locate a name collision

An authenticated conflict returns JSON-RPC `RequestFailed` (`-32803`).
The message suggests choosing another name or renaming the conflicting
binding. The error's `data` identifies the existing name in its open
document. For example, renaming `add` to `subtract` in the calculator
can produce this location for the already-declared function.

```json
{
  "kind": "declaration",
  "textDocument": {"uri": "file:///example/src/core.spx", "version": 8},
  "range": {
    "start": {"line": 9, "character": 3},
    "end": {"line": 9, "character": 11}
  }
}
```

The planner checks declarations first, then import aliases, in compiler
source order within each set. An alias conflict has `kind` equal to
`import` and highlights only the local binding after `as`. The URI can
differ from the requested document. Check the version before jumping
to the conflict. Stale or incomplete evidence cannot produce this error.
There is no partial edit on a conflict.

## Checked edit boundary

The server constructs edits in original source coordinates and submits
the complete proposed project to the configured compiler. It retains
other unsaved bytes. When a rename restores the disk contents exactly,
the compiler reauthenticates the disk revision. Otherwise the server
uses a [revision-bound overlay](PROJECT-OVERLAY-V1.md).

The proposal must preserve the ordered source paths, every declaration
ID, import binding, call target and caller. Only the expected spelling
changes and resulting byte offsets may differ. The server checks the
locations of the quoted IDs separately. It also checks open document
versions, epochs and exact bytes again before returning the edit.

A success contains `documentChanges`, one entry per affected URI with
its accepted integer version (null for a closed member) and ordered,
nonoverlapping text edits.
The client decides whether to apply the entire result. Reject an edit
if any version has changed. Applying individual files can temporarily
break cross-file checks. The server never writes source.

A closed affected member without the opt-in, blocked snapshot, invalid name, stale check,
unverifiable edit or exceeded budget yields `null`. A client lacking
versioned edit support cannot invoke either rename method. The
[shared rename planner](../scripts/editor_lsp/module_rename.py) bounds
the proposed source set at 256 KiB by default. Launching with
`--project-wide` allows 2 MiB in total with the same 256 KiB limit
per member. Both profiles admit at most 32,768 edits.
The compact workspace edit is limited to 4 MiB.

[Boundary tests](../scripts/editor_lsp/test_project_rename.py) cover
forged projections, shifted identity spans and changes during review.
[Live tests](../scripts/editor_lsp/test_project_rename_live.py) replay
versioned edits in UTF-8 and UTF-16, exercise both alias policies and
check that the files on disk stay unchanged.
