// What `semaprax_main` reads: the options `args`, an array of strings, and `stdin`,
// a Uint8Array or a string. An absent one is empty. The checks and their sentences
// are those of `semaprax run`. `token` numbers the texts of the arguments.
function createProgramInput(options, encoder, token) {
  const refuse = sentence => { throw new RangeError(sentence); };
  const encode = (text, sentence) => {
    if (text.length > __SEMAPRAX_INPUT_LIMIT__) refuse(sentence);
    // A lone surrogate has no UTF-8.
    if (/\p{Surrogate}/u.test(text)) throw new TypeError("SEMAPRAX program input is not well-formed Unicode");
    return encoder.encode(text);
  };
  const { args = [], stdin = "" } = options;
  if (!Array.isArray(args) || !args.every(text => typeof text === "string")) {
    throw new TypeError("SEMAPRAX option args is not an array of strings");
  }
  if (typeof stdin !== "string" && !(stdin instanceof Uint8Array)) {
    throw new TypeError("SEMAPRAX option stdin is not a Uint8Array or a string");
  }
  if (args.length > 16) refuse("SEMAPRAX single-file command accepts at most 16 arguments");
  if (args.some(text => text.includes("\0"))) refuse("command-line program arguments must not contain NUL bytes");
  const given = new Map(), carriers = [];
  let total = 0;
  for (const text of args) {
    const bytes = encode(text, "__SEMAPRAX_ARGUMENTS_REFUSAL__"), number = token();
    total += bytes.length;
    if (total > __SEMAPRAX_INPUT_LIMIT__) refuse("__SEMAPRAX_ARGUMENTS_REFUSAL__");
    given.set(number, bytes);
    carriers.push(BigInt.asIntN(64, ((0x80000000n | BigInt(number)) << 32n) | BigInt(bytes.length)));
  }
  if (stdin.length > __SEMAPRAX_INPUT_LIMIT__ - total) refuse("__SEMAPRAX_STDIN_REFUSAL__");
  const input = typeof stdin === "string" ? encode(stdin, "__SEMAPRAX_STDIN_REFUSAL__") : new Uint8Array(stdin);
  if (input.length > __SEMAPRAX_INPUT_LIMIT__ - total) refuse("__SEMAPRAX_STDIN_REFUSAL__");
  let unread = true;
  return Object.freeze({
    // Every call of `semaprax_main` reads the same input.
    begin() { unread = true; },
    // The bytes of an argument, or undefined. They are no value of the program, so
    // they count towards no limit of its values, and nothing drops them.
    argument: ({ token, length }) => {
      const bytes = given.get(token);
      return bytes?.length === length ? bytes : undefined;
    },
    length: () => BigInt(carriers.length),
    // Zero, which is no carrier, stands for a failure here and in `read`.
    carrier: index => carriers[Number(BigInt.asUintN(64, index))] ?? 0n,
    read(allocate) {
      if (!unread) return 0n;
      unread = false;
      return allocate(input);
    },
  });
}

function readingInstance(result, programInput) {
  const main = result.instance.exports.semaprax_main;
  const semaprax_main = () => {
    programInput.begin();
    return main();
  };
  const exports = Object.freeze({ ...result.instance.exports, semaprax_main });
  return Object.freeze({ ...result, instance: Object.freeze({ exports }) });
}
