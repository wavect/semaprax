# Public Project Scaffold Capsule v9: short spellings in the project guide

Status: implemented with focused local scaffold tests.

Audience: people and agents starting projects, and compiler contributors.

`semaprax project-scaffold --name <name> --layout current` and `semaprax new`
select `semaprax.project-scaffold.v9`. It derives the
[v8 capsule](PROJECT-SCAFFOLD-V8.md) and changes only `AGENTS.md`, which no
longer says that range `for` and casts are missing: it names functions without a
result, the short spellings, and loop bodies without a final value.

The digest domain is `semaprax.project-scaffold.digest.v9` followed by NUL,
framed as in v8. Replay still recognizes v8 and compares its exact earlier
bytes (`ScaffoldLayout::CurrentV8`). Relabeling a schema or substituting a
digest refuses with `SPX-J115`. The capsule grants no authority.

Owning gates are
`scaffold::current_guidance_capsule_preserves_legacy_sources_and_replays_all_templates`
and `scaffold_cli::public_cli_current_guidance_is_exact_replayable_and_inert`.
