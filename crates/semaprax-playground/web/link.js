// A link holds the program in its fragment: `#1.` and the base64url text of the
// deflated JSON list `[source, arguments, stdin]`.

const VERSION = "1.";
const MAX_STATE_BYTES = 1024 * 1024;

async function through(bytes, stream, limit = Infinity) {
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

export async function encode({ source, arguments: list, stdin }) {
  const text = new TextEncoder().encode(JSON.stringify([source, list, stdin]));
  const packed = await through(text, new CompressionStream("deflate-raw"));
  let binary = "";
  for (const byte of packed) binary += String.fromCharCode(byte);
  return VERSION + btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

/** The program of a fragment, or `null` when there is none. */
export async function decode(fragment) {
  const text = fragment.replace(/^#/, "");
  if (text === "") return null;
  if (!text.startsWith(VERSION)) throw new Error("the link has an unknown form");
  const body = text.slice(VERSION.length).replaceAll("-", "+").replaceAll("_", "/");
  const packed = Uint8Array.from(atob(body), (character) => character.charCodeAt(0));
  const bytes = await through(packed, new DecompressionStream("deflate-raw"), MAX_STATE_BYTES);
  const state = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  const [source, list, stdin] = Array.isArray(state) ? state : [];
  const texts = typeof source === "string" && typeof stdin === "string" &&
    Array.isArray(list) && list.every((item) => typeof item === "string");
  if (!texts) throw new Error("the link holds no program");
  return { source, arguments: list, stdin };
}
