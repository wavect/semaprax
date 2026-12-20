# Semaprax for Visual Studio Code

Official Visual Studio Code support for the Semaprax programming language, published by [Wavect GmbH](https://wavect.io).

**Marketplace publisher:** Wavect  
**Extension ID:** `wavect.semaprax`

Semaprax is an experimental AI-agent-native systems programming language built around stable semantic identity, compiler-checked meaning, explicit effects, ownership, contracts, typed transformations, and reproducible source review.

> **Preview software**
> Semaprax is currently alpha research software. The language, graph schemas, diagnostics, ABIs, and editor workflows may change. Do not use it for production or safety-critical workloads yet.

## What you get

- `.spx` syntax highlighting, bracket matching, comment toggling, and auto-closing pairs
- Compiler diagnostics on save and explicit project checks
- Semantic navigation by stable declaration identity instead of text matching
- Cross-project caller discovery and code lenses
- Ownership, contract, and effect inspection
- Safe semantic rename workflows
- Saved-source candidate sessions with immutable source-diff previews
- Compiler-admitted repair proposals for rejected transformations
- Typed-hole workflows with checked fill suggestions
- Candidate interpreter-test tasks with explicit cancellation and bounded authority
- Agent-definition inspection and trace/evidence transcript viewing
- Read-only local token-report snapshots

The extension does not silently discover, run, or download a compiler (discovered candidates are only offered for you to select), and it does not grant itself build, commit, approval, publication, or network authority.

## Requirements

Install a Semaprax compiler first; the [installation guide](../../handbook/getting-started/install.md) ([online](https://github.com/wavect/semaprax/blob/main/handbook/getting-started/install.md)) covers the options. The extension never downloads or runs a compiler on its own.

## Select your compiler

A status bar item shows the compiler state. Click it, or run **SEMAPRAX: Configure Compiler** from the command palette, and choose:

- **Select installed compiler...** opens a file picker for the `semaprax` executable.
- A listed candidate: known per-user install locations (`$HOME/.semaprax/bin/semaprax`, `%LOCALAPPDATA%\Programs\Semaprax\bin\semaprax.exe`, Homebrew's `/opt/homebrew/bin` and `/usr/local/bin`) and `semaprax` entries on your `PATH` that exist on disk. Candidates are only listed; none is run until you select it.
- **Re-check current compiler** and **Open installation guide**.

After you select a file, the extension runs `version --json` and `help all` once on that executable (directly, without a shell, with a 10 second and 256 KiB bound) to confirm it is a Semaprax compiler, and only then saves the absolute path to your **user** settings. Cancelling, or selecting something that fails the check, changes nothing and keeps any working selection. Saving an `.spx` file then publishes compiler diagnostics in the Problems panel; no manifest, host policy, or session is needed for that.

Status bar states:

| State | Meaning |
| --- | --- |
| select compiler | No compiler is selected. Diagnostics are off; no prompt appears on save. |
| compiler *x.y.z* | Ready for diagnostics on save. The tooltip lists any missing prerequisite for saved-source sessions and warns when `semaprax` on `PATH` is a different installation. |
| compiler unavailable | The selected file was moved, removed, or cannot start. Select it again to repair. |
| incompatible compiler | The executable did not answer the version contract or does not advertise `check`. |
| untrusted workspace | Nothing is executed until the workspace is trusted. |

Which advanced features are offered depends on the selected executable's own `help all` catalog, not on its file name.

The selection is stored in the machine-scoped setting `semaprax.compilerPath`; workspace and folder values are never used to choose the executable. You may still set it by hand:

```json
{
  "semaprax.compilerPath": "/absolute/path/to/semaprax"
}
```

Saved-source sessions additionally need the project manifest and host policy, and a compiler that advertises `serve-workspace-mcp`:

```json
{
  "semaprax.manifestPath": "/absolute/project/semaprax.toml",
  "semaprax.hostPolicyPath": "/absolute/path/to/host-policy.json"
}
```

These are machine-scoped settings. Workspace and folder overrides are intentionally not trusted for compiler or host-policy selection.

## Preview an unsaved proof change

In a trusted local workspace on POSIX, open a standalone `.spx` file,
make an edit and run **SEMAPRAX: Preview Unsaved Proof Changes**. Read
**SEMAPRAX Proof Preview** for the saved and current proof decisions, lost
or recovered obligations and contract findings. No source is saved or applied.
Run it again after changing the file. Files belonging to a project are refused.

Set absolute paths in your machine's user settings. Use a trusted compiler
(`semaprax.compilerPath`), Python with z3-solver (`semaprax.proofPythonPath`),
a trusted checkout's `scripts/graph_review/buffer_preview.py`
(`semaprax.proofDriverPath`) and an existing private directory for temporary
source copies (`semaprax.proofScratchPath`). The driver and its sibling
modules are external dependencies. The extension installs nothing. These
tools can see both versions of your source. Keep them outside untrusted projects.

`semaprax.proofProfile` defaults to `body`, which checks contract
compatibility separately. `calls`, `templates` and `induction` show
`unchecked` for compatibility. Expect a review decision when compatibility
is unchecked. Inputs are limited to 1 MiB each and previews to 90 seconds.

### Reuse one private verifier

Set `semaprax.proofReuse` to `true` in user settings to keep a local
worker between explicit previews. The default is `false`. The first
request sends saved and unsaved bytes. Later requests send the complete
new buffer. The `body` profile can reuse proved results for unchanged
independent functions. Other profiles can reuse the saved baseline.
The worker holds private source and evidence until retired. It expires
after 60 idle seconds or 128 requests. Saving, closing, switching files,
losing trust or changing relevant settings retires it. Editing while a
check is running cancels that check. Invoke the command again for the
new version. No background proof job runs when you type.

## Quick start

1. Install Semaprax (see the installation guide above).
2. Open a project containing `.spx` files.
3. Run **SEMAPRAX: Configure Compiler** and select your `semaprax` executable.
4. Save an `.spx` file to get compiler diagnostics, or run **SEMAPRAX: Check Project** from the command palette.
5. Use semantic commands such as **Go to Declaration by Stable ID**, **Show Callers of a Declaration**, and **Show Ownership, Contracts, and Effects**.

To try Semaprax without installing it globally:

```sh
git clone https://github.com/wavect/semaprax.git
cd semaprax
cargo run --locked -p semaprax -- check examples/meaning.spx
cargo run --locked -p semaprax -- run examples/meaning.spx
```

See the [installation guide](../../handbook/getting-started/install.md) for prerequisites and installation options.

## Saved-source and typed-intent workflows

Standalone checks compare up to 16 MiB of saved source before and after the
compiler runs. If the file becomes unreadable, its bytes change or the editor
closes or replaces the document, the previous diagnostics stay visible.
A change reversed before the second read can go undetected. Project checks
and diagnostics contributed by other files keep their open-document checks.

The advanced editor workflow is intentionally explicit. A session is bound to saved source, a selected manifest, and a selected host policy. Candidate changes are prepared in memory, tied to exact revisions, and reviewed before any separately-authorized publication step.

A typical flow is:

1. **SEMAPRAX: Start Saved-Source Session**
2. **SEMAPRAX: Open Candidate**
3. **SEMAPRAX: Select Stable Target ID**
4. **SEMAPRAX: Show Target Change Catalog** or **New Typed Intent Scratch**
5. **SEMAPRAX: Apply Active Typed Intent**
6. **SEMAPRAX: Preview Candidate Source Diff**

For incomplete work, the extension also exposes typed-hole planning, contextual inspection, checked suggestions, exact fill submission, and explicit draft completion.

## Safety and authority boundaries

The extension is designed around narrow local authority:

- compiler paths come from user/machine settings, never workspace settings
- compiler processes are invoked directly, never through a shell
- check/navigation runs are bounded by time and output limits
- dirty or changed source invalidates revision-sensitive results instead of reusing stale positions
- source review is shown through read-only virtual documents
- candidate operations remain revision-bound
- build, commit, approval, publication, arbitrary package installation, and direct native execution are intentionally outside the extension command surface

The compiler remains the semantic verifier. The extension does not infer semantic correctness from editor text.

## Commands

Open the VS Code command palette and search for `SEMAPRAX:`. The extension currently contributes commands for:

- project checking
- saved-source session start/stop/refresh
- candidate creation and target selection
- typed intents and diagnostic recovery
- compiler-admitted repairs
- source-diff preview
- candidate interpreter-test tasks and cancellation
- typed-hole planning and filling
- declaration navigation and caller discovery
- documentation, ownership, contracts, effects, and cleanup-plan inspection
- safe rename
- agent inspection and trace/evidence transcripts
- **SEMAPRAX: Show Token Report**, which opens one user-selected local report
  snapshot without starting a session, calling the compiler, or refreshing source

## Settings

| Setting | Default | Purpose |
| --- | --- | --- |
| `semaprax.compilerPath` | empty | Absolute Semaprax compiler path |
| `semaprax.checkOnSave` | `true` | Run read-only project/file checks when saved |
| `semaprax.checkWhileEditing` | `false` | Opt into read-only checks of unsaved standalone buffers |
| `semaprax.codeLens` | `true` | Show stable identity, effects, and contract metadata above declarations |
| `semaprax.manifestPath` | empty | Absolute `semaprax.toml` path for saved-source sessions |
| `semaprax.hostPolicyPath` | empty | Absolute existing host-policy JSON path |

## Project links

- [Semaprax repository](https://github.com/wavect/semaprax)
- [Getting started](https://github.com/wavect/semaprax#readme)
- [Installation guide](https://github.com/wavect/semaprax/blob/main/docs/INSTALL.md)
- [Agent quick reference](https://github.com/wavect/semaprax/blob/main/docs/AGENT-QUICK-REFERENCE.md)
- [Issue tracker](https://github.com/wavect/semaprax/issues)
- [Wavect GmbH](https://wavect.io)

## Deep technical notes and verification evidence

The previous editor-adapter README contained detailed protocol, evidence, task-controller, typed-hole, repair, navigation, and authority-boundary documentation. It is preserved verbatim in [TECHNICAL.md](TECHNICAL.md) so Marketplace users get a concise landing page without losing the implementation evidence and exact behavioral boundaries.

## Development

This extension is intentionally zero-build CommonJS and uses VS Code APIs plus Node built-ins.

Run the authored Node tests with:

```sh
node --test test/*.test.js
```

The repository also contains a real VS Code Extension Host evidence runner for integration-level verification against exact source subjects.

## License

Apache License 2.0. See [LICENSE](LICENSE).

Standalone semantic navigation and lenses compare a bounded saved-source
snapshot across the compiler query. Declaration and reference reveals also
recheck the destination bytes and editor buffer through picker, open and show
boundaries. Project destinations are captured after their query, so those
checks cover later drift and do not authenticate bytes read by the earlier
compiler process. A transient mutate-and-restore race during any compiler
read still requires compiler-supplied source-byte provenance.

Format Document supports a clean standalone `.spx` file in a trusted workspace
when the machine compiler path is configured. The adapter asks the compiler
for a read-only `fmt --check --edits` preview, reconstructs the complete result
and checks both source and canonical SHA-256 digests before returning editor
edits. It rejects changed, unreadable, malformed and oversized inputs.
Project formatting remains outside this provider. The
before/after checks cannot attest a transient mutate-and-restore race during
the compiler read.

Rust-import hover, definition, completion and quick-fix suggestions compare
both the saved source and the selected local Rust API index before and after
the compiler request. Drift returns no suggestion or edit. These comparisons
likewise detect observed changes and do not authenticate a transient change.

The Outline view and declaration-name hover query the configured compiler on
clean saved source. They show stable identities and compiler signatures for
name-token spans, with UTF-16 editor coordinates. They do not infer call-site
references or full declaration bodies. Project views select declarations from
the current document. They check that document around the query, while other
Project inputs retain the existing query provenance limits. Unsaved Project
buffers, cancelled requests and sources observed to change produce no symbols
or hover.

A dirty standalone source can also request Format Document, Outline, code lenses,
declaration-name hover and Go to Declaration by Stable ID. Debounced live
diagnostics appear in a separate transient collection only when the machine
setting `semaprax.checkWhileEditing` is enabled. It defaults to `false` and
is independent of `semaprax.checkOnSave`. Turning it off cancels pending
checks and clears transient results. Changing or closing the buffer clears
its transient results. The saved-file diagnostic ledger stays separate.

With live checks enabled, place the cursor on a SEMAPRAX error and invoke
**Quick Fix**. If the selected compiler can check a complete repair, choose
**Apply N checked SEMAPRAX edits to this buffer**. The batch covers the
whole unsaved standalone module. It can correct whole-line comment markers,
a stray function-body `=`, integer suffixes and simple string concatenations.
The compiler regenerates the proposed text before VS Code receives an edit.
A changed buffer, a cancelled request or any remaining unsupported error
withholds the batch. The extension does not save the file or run tests.
Review the changes before saving.
The editor sends the current in-memory UTF-8 bytes
through the compiler's explicit bounded `editor-buffer` stdin route. It checks
the response's exact source digest and the document identity, version and
bytes before exposing results. Formatting returns proposed editor edits and
does not save the file. Unsaved Project members remain unsupported because a
single buffer does not capture their full dependency closure.

For the compiler's admitted standalone call subset, Go to Definition, Find All
References and Rename use resolved stable identities and exact source-token
spans. Both saved and dirty buffers are supported; Project members and
unsupported call shapes are refused. Rename proposes editor edits after the
compiler validates the candidate and the extension replays and hashes every
edit. It does not write the file. The editor must still apply the proposed
edits; the extension checks the document again before returning them.

For admitted standalone direct calls, call-site hover shows the stable target
identity and direct-use count. Go to Definition and rename preparation use the
compiler's compact cursor response; Find References and rename validation still
use the complete index. These features require the same trusted snapshot and
refuse unsupported source, invalid UTF-16 positions or stale responses.

Project declaration navigation, outline, hover and lenses capture the canonical
manifest, every declared local source and each local dependency-subject JSON
before the compiler query. If a `.semaprax-strict-law` selection exists, they
also capture its marker and the exact selected revision entry, manifest,
workspace manifest and declared retained sources. They recheck these inputs and
open-document state before publishing or revealing a result, including across a
picker or editor open. Unselected revision-store entries are not read. Bundled
dependencies and Rust crate declarations remain bound through the manifest. A
dirty input, invalid selection, symlink, limit overrun or drift refuses the
result. These are before/after checks, not locks: a transient change restored
between reads can escape detection. Check-on-save and other project commands
retain their own existing semantics.

For a selected strict-law root, declaration navigation and lenses request
`query <project> --inspect-project --json`. This restricted read returns
declarations only. Generic queries still refuse the selection. No solver runs
and a failed inspection never falls back to generic access. The
[installed-policy regression](test/strict-law/README.md) exercises the real
compiler and the adapter together.
