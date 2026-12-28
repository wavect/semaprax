// Calls the compiler module (`src/abi.rs`): one JSON request, one JSON answer.

const encoder = new TextEncoder();
const decoder = new TextDecoder();

function output(exports) {
  const bytes = new Uint8Array(
    exports.memory.buffer,
    exports.playground_output(),
    exports.playground_output_length(),
  );
  return decoder.decode(bytes);
}

/** What ended an instance: its own message, or what the browser says. */
export function describeTrap(error, exports) {
  if (error instanceof RangeError) {
    return "The run needs more stack than this browser gives a program. " +
      "Try a loop in place of deep recursion, or run the program on the command line.";
  }
  let message = "";
  try {
    message = output(exports);
  } catch {
    // The instance cannot say more.
  }
  return `The compiler stopped: ${message || error.message}`;
}

/** Answers one request. A trap ends the instance: make another one after it. */
export function ask(exports, request) {
  const bytes = encoder.encode(JSON.stringify(request));
  const place = exports.playground_input(bytes.length);
  if (place === 0) return { refused: "the request is too long" };
  new Uint8Array(exports.memory.buffer, place, bytes.length).set(bytes);
  exports.playground_answer();
  return JSON.parse(output(exports));
}
