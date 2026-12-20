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
