// What `env_len`, `env_name_utf8` and `env_value_utf8` read: the option `env`, an
// object of strings by name. An absent one is empty; the environment of the process
// is never read. `token` numbers the texts.
function createProgramEnvironment(options, encoder, token) {
  const { env = {} } = options;
  if (env === null || typeof env !== "object" || Symbol.iterator in env) {
    throw new TypeError("SEMAPRAX option env is not an object of strings by name");
  }
  const refuse = () => {
    throw new RangeError("SEMAPRAX option env has at most __SEMAPRAX_ENVIRONMENT_ENTRIES__ variables and __SEMAPRAX_ENVIRONMENT_BYTES__ bytes of names and values together");
  };
  const given = Object.entries(env);
  if (given.length > __SEMAPRAX_ENVIRONMENT_ENTRIES__) refuse();
  let total = 0;
  const encode = text => {
    if (text.length > __SEMAPRAX_ENVIRONMENT_BYTES__ - total) refuse();
    const bytes = encoder.encode(text);
    total += bytes.length;
    if (total > __SEMAPRAX_ENVIRONMENT_BYTES__) refuse();
    return bytes;
  };
  const entries = given.map(([name, value]) => {
    if (typeof value !== "string") throw new TypeError(`SEMAPRAX option env has no string for ${JSON.stringify(name)}`);
    if (name === "" || /[=\0]/.test(name) || value.includes("\0")) {
      throw new TypeError(`SEMAPRAX option env has an invalid name or value: ${JSON.stringify(name)}`);
    }
    // A lone surrogate has no UTF-8.
    if (/\p{Surrogate}/u.test(name + "\0" + value)) throw new TypeError("SEMAPRAX program input is not well-formed Unicode");
    return [encode(name), encode(value)];
  });
  // The order of the other engines: by the bytes of the names, which differ.
  entries.sort(([left], [right]) => {
    const at = left.findIndex((byte, index) => byte !== right[index]);
    return at < 0 ? -1 : left[at] - (right[at] ?? -1);
  });
  const texts = new Map();
  const carriers = entries.map(entry => entry.map(bytes => {
    const number = token();
    texts.set(number, bytes);
    return BigInt.asIntN(64, ((0x80000000n | BigInt(number)) << 32n) | BigInt(bytes.length));
  }));
  // Zero, which is no carrier, stands for an index past the last variable.
  const at = side => index => carriers[Number(BigInt.asUintN(64, index))]?.[side] ?? 0n;
  return Object.freeze({
    // The bytes of a name or a value, or undefined. As those of an argument, they
    // count towards no limit, and nothing drops them.
    text: ({ token, length }) => {
      const bytes = texts.get(token);
      return bytes?.length === length ? bytes : undefined;
    },
    length: () => BigInt(carriers.length),
    name: at(0),
    value: at(1),
  });
}
