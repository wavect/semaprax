# SEMAPRAX authoring guide

Status: executable qualification pending.
Audience: developers and agents writing SEMAPRAX programs.

## Source

Run `semaprax fmt <file>` before `semaprax check <file>`.
Build with `semaprax build <file> --target native -o <path>`.
`fused-construction-v1` requires `--managed-bytes N`.
Web profiles include `internal-strings-v1` or `text-toolkit-v1`.

Count with `for i in 0..n { total += i; }`. Declared `Option` and `Result` admit
`Some(x)`, `None`, `Ok(v)`, `Err(e)`.

## Project

Use `semaprax help new`, then `semaprax new <directory> --template <template>`.
`semaprax.toml` declares modules, tests, dependencies, capabilities, targets
and profile. Run `semaprax check <directory>` and follow the README.
Project profiles are distinct from single-file web profiles.

`source-command-file-text` declares `source-command.v1`, `argv-utf8+file-text.v1`
and `native64`. It refuses Web, Wasm and npm.

## Discovery

- Routes `semaprax help language author:routes`
- Checked tasks `semaprax help language author:tasks`
- Operations `semaprax help language author:find:<word>:0`
- Library search `semaprax help language find:<word>:0`
- Signatures `semaprax help library <module|name|stable-id>`
- Examples `semaprax help shapes <kind|stable-id|path#stable-id>`
- Syntax `semaprax help language <topic>`
- Reference `semaprax help language all`
- Statement-tail exits `semaprax help language author:lexical-exits`

Help grants no capability or profile.
