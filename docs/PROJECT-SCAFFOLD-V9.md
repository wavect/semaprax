# Public Project Scaffold Capsule v9: current guidance and a test that calls the code

Status: implemented with focused local scaffold tests.

Audience: people and agents starting projects, and compiler contributors.

`semaprax project-scaffold --name <name> --layout current` and `semaprax new`
select `semaprax.project-scaffold.v9`. It derives the
[v8 capsule](PROJECT-SCAFFOLD-V8.md) and changes three things:

- `AGENTS.md` no longer says that range `for` and casts are missing: it names
  functions without a result, the short spellings, and loop bodies without a
  final value.
- The calculator `src/tests.spx` imports the project's `add` and compares
  `add(19, 23)` with 42, so breaking `add` fails `semaprax test .`. The library,
  service, stream and collection-record tests already call their own functions.
  `source-command-file-text` has no function besides its command.
- Every template gains a last file, `.gitignore`, with the build outputs the
  guides name: `/app`, `/dist/` and `/web/`.

The digest domain is `semaprax.project-scaffold.digest.v9` followed by NUL,
framed as in v8. Replay still recognizes v8 and compares its exact earlier
bytes (`ScaffoldLayout::CurrentV8`). Relabeling a schema or substituting a
digest refuses with `SPX-J115`. The capsule grants no authority.

Owning gates are
`scaffold::current_guidance_capsule_preserves_legacy_sources_and_replays_all_templates`
and `scaffold_cli::public_cli_current_guidance_is_exact_replayable_and_inert`.

`scaffold::breaking_the_generated_function_fails_the_generated_test` owns the
test behaviour.
