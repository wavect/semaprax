### Web command inputs and lint rules

- On the web: with only argument, stdin, `fs.read`, environment, clock and output effects,
  `--target web` builds; load it with `instantiateBytes(bytes,
  { args: ["a"], stdin: "text", files: { "a.txt": "text" }, env: { NAME: "value" }, clockMs: Date.now() })`.

`check FILE --lint`: `SPX-LINT010` environment text reaches an output,
`SPX-LINT013` unchecked input becomes a path, host, URL or command
(`@audit("reason")` before the one-call statement accepts it), `SPX-LINT019` an
effect that nothing needs, `SPX-LINT020` a literal argument that a `requires`
refuses, `SPX-LINT021` a value replaced before it is read ([rules](LINT-V1.md)).
