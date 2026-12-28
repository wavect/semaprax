// A link holds the program in its fragment: `#1.` and the base64url text of the
// deflated JSON list `[source, arguments, stdin]`.

const VERSION = "1.";
const MAX_STATE_BYTES = 1024 * 1024;
// Even incompressible states need room for the deflate block headers.
const MAX_PACKED_BYTES = MAX_STATE_BYTES + 64 * 1024;
const MAX_BODY_CHARS = Math.ceil(MAX_PACKED_BYTES * 4 / 3);

async function through(bytes, stream, limit) {
  const reader = new Blob([bytes]).stream().pipeThrough(stream).getReader();
  const parts = [];
  let length = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    length += value.length;
    if (length > limit) {
      await reader.cancel();
      throw new Error("the link holds too much text");
    }
    parts.push(value);
  }
  return new Uint8Array(await new Blob(parts).arrayBuffer());
}

// Each LF ends an argument. An unterminated final line also counts.
export function readArguments(text) {
  return text === "" ? [] : text.replace(/\n$/, "").split("\n");
}

export function showArguments(list) {
  if (list.some((item) => /[\r\n]/.test(item))) {
    throw new Error("an argument must fit on one line");
  }
  return list.join("\n") + (list.at(-1) === "" ? "\n" : "");
}

export async function encode({ source, arguments: list, stdin }) {
  const text = new TextEncoder().encode(JSON.stringify([source, list, stdin]));
  if (text.length > MAX_STATE_BYTES) throw new Error("the link holds too much text");
  const packed = await through(text, new CompressionStream("deflate-raw"), MAX_PACKED_BYTES);
  let binary = "";
  for (const byte of packed) binary += String.fromCharCode(byte);
  return VERSION + btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

/** The program of a fragment, or `null` when there is none. */
export async function decode(fragment) {
  const start = fragment.startsWith("#") ? 1 : 0;
  if (fragment.length - start > VERSION.length + MAX_BODY_CHARS) {
    throw new Error("the link holds too much text");
  }
  const text = fragment.slice(start);
  if (text === "") return null;
  if (!text.startsWith(VERSION)) throw new Error("the link has an unknown form");
  const body = text.slice(VERSION.length).replaceAll("-", "+").replaceAll("_", "/");
  const packed = Uint8Array.from(atob(body), (character) => character.charCodeAt(0));
  if (packed.length > MAX_PACKED_BYTES) throw new Error("the link holds too much text");
  const bytes = await through(packed, new DecompressionStream("deflate-raw"), MAX_STATE_BYTES);
  const state = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  const [source, list, stdin] = Array.isArray(state) ? state : [];
  const texts = typeof source === "string" && typeof stdin === "string" &&
    Array.isArray(list) && list.every((item) => typeof item === "string");
  if (!texts) throw new Error("the link holds no program");
  return { source, arguments: list, stdin };
}
