# Reading project import diagnostics

Status: Project tooling reference.

Audience: compiler and project tooling developers.

When `semaprax check . --json` rejects a `use` with `SPX-G172`, the path
and location still identify the rejected import. The optional `help` field
also appears in the human diagnostic. Neither route edits project files.

| Cause | What to check |
| --- | --- |
| Incorrect provider or declaration kind | Follow the quoted `semaprax query` command from the project root. Compare the explicit `@id`, owner module, and `function`, `type`, or `protocol` kind. |
| Automatic identity | Give the provider declaration a persistent explicit `@id` and reference it at the import site. |
| Repeated target | Reuse the alias at the first import's line and column. |
| Alias collision | Check the named earlier import, local declaration, interface import or reserved name. Choose a fresh alias and update its uses. |
| Missing module | A unique explicit identity in a different listed provider can identify the owner even when the requested module name has a typo. Self imports retain their own explanation. |

The graph uses its existing inventory. A display-name match cannot retarget
an import. The graph truncates identity and alias labels at a UTF-8 boundary
before escaping them. Quoted provider paths come from the validated inventory.

When the graph has no owner hint, the [project loader](PROJECT-MANIFEST-V1.md)
can inspect unlisted portable `.spx` siblings of listed sources after failure.
It bounds the search to 512 directory entries, 1 MiB per file, and 4 MiB
of candidate source in total. Candidate paths are ordered before reading.
A parse error in a recognizable module reports the file and parser location.
Two matching headers, a mismatched identity or kind, and an incomplete scan
each suppress the instruction to add a file. The positive hint requires a
single parsed candidate with the requested explicit identity and kind.
Only a fresh project check after editing `sources` can establish admission.

The [project regressions](../tests/project/manifest_hints.rs) exercise rejected
imports and corrected projects. The [CLI fixture](../tests/project_cli_v1.rs)
pins the existing human and JSON wording for the unique provider.

## Preview one missing import

Run `semaprax check semaprax.toml --preview-import --json` to ask for a
checked insertion. To repeat against the same inputs, put
`--if-inputs <sha256>` immediately before `--json`, using the previous
`inputs` value. The manifest operand must name `semaprax.toml` explicitly.

The preview covers canonical `semaprax.project.v1` manifests and canonical
listed sources without permits or function effects. The original project
must report only `SPX-T203` for one missing function name in one file. The
importer starts with its `module` line. Exactly one other listed source must
declare the function with an explicit identity. The name excludes `main`
and uses ASCII identifier characters. The identity uses ASCII letters,
digits, dots, underscores or hyphens. Both are limited to 128 bytes and
the provider module to 240 bytes. Existing project limits still apply.

The compiler inserts one `use function` line after the module header in
memory and builds the whole project again. The original files stay held
until their paths and bytes pass the final recheck. The preview never
adds sources, dependencies or permissions, writes an edit, executes code
or publishes a generation. Existing diagnostic hints and file fixes are
unchanged.

The single JSON response uses schema `semaprax.project-import-preview.v1`.

- Exit 0 and `status: "verified"` describe the candidate. `revision` and
  `graph` are its project revision and semantic graph digest. The original
  broken project has no verified revision.
- `provider` identifies the listed `path`, `module`, persistent `id` and
  function `name`. The single `edit` gives the importer's relative `path`,
  equal zero-based UTF-8 byte offsets `start` and `end`, and the exact
  `replacement` including LF. `before` and `after` hash the complete
  importer before and after insertion. `manifest` hashes the manifest bytes.
- `inputs` hashes the ASCII domain `semaprax.project-import-inputs.v1`
  followed by a NUL byte, then the manifest and each listed path and its
  source in manifest order. Each field after the domain is prefixed by
  its byte length as a little-endian unsigned 64-bit integer. Hashes use
  `sha256:` followed by 64 lowercase hex digits.
- Exit 1 returns only the schema and `status: "refused"` for stale inputs,
  unsupported projects, ambiguity, conflicts, failed authentication or
  any remaining build error. A clean project also has no edit. Malformed
  arguments, including malformed hashes, exit 2.

A client must revalidate the input bytes before making its own edit.
The preview grants no write authority. The [CLI regressions](../tests/project_cli_v1/import_preview.rs)
compare the proposed revision and graph with an independently loaded project.
