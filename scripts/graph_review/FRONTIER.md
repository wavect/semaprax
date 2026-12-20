# Effect frontier

`effect_frontier.py --compiler PATH --source FILE --target STABLE_ID --effect dotted.token --scratch ABSOLUTE_DIR` produces a static proposal for adding a declaration effect. It follows reverse local call edges, reporting shortest deterministic target-to-caller paths. A caller already declaring the exact token stops propagation along that path; another path may still reach its callers. `missing_module_permit` separately reports exact absence from module permits.

The full `semaprax.effect-frontier.v1` receipt binds compiler, tool, source and graph digests and checked graph revision. `--verify FULL` requires exact full receipt replay. `--compact` emits a digest and counts of the full receipt, and may be combined with `--verify FULL`. `--max-bytes N` fails closed if output exceeds the limit; it does not truncate.

The admitted graph is a deliberately bounded checked local module subset: unsupported expressions, host operations, imports, callable forms, ambiguous identities and bounds are refused. Effects need not be filesystem effects; this is a declaration-based proposal, not proof of effect validity, runtime execution, capability authority, or executable support. It does not edit source or grant permissions. Full compiler verification remains necessary after any change.
