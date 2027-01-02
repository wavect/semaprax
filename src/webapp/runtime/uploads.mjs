// Strict streaming multipart/form-data for declared upload fields. Bytes stay
// in bounded memory until the ordinary row publication. Nothing here opens a
// file, so a refused, interrupted or abandoned request leaves nothing behind.
import { createHash } from "node:crypto";
import { Upload, uploadName } from "./runtime.js";

export const ROW_PART = "~row"; // not an identifier, so no field can use it
export const ROW_LIMIT = 1 << 20;
export const STORED_LIMIT = 16 << 20;
const HEADER_LIMIT = 4096, CONCURRENT = 4;

export class UploadError extends Error {
  constructor(status, message) { super(message); this.status = status; }
}
const malformed = (why = "malformed multipart body") => { throw new UploadError(400, why); };

export const isMultipart = (type) => /^multipart\/form-data(?:[ \t]*;|$)/i.test(type ?? "");
function boundaryOf(type) {
  const match = /^multipart\/form-data[ \t]*;[ \t]*boundary=(?:"([0-9A-Za-z'()+_,.\/:=?-]{1,70})"|([0-9A-Za-z'+_.-]{1,70}))[ \t]*$/i.exec(type);
  if (!match) malformed("invalid multipart boundary");
  return match[1] ?? match[2];
}

// Only the two headers browsers send. A file name is returned as data.
function partHeaders(bytes) {
  let text;
  try { text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes); }
  catch { malformed("invalid part headers"); }
  const seen = new Map();
  for (const line of text.split("\r\n")) {
    const match = /^(content-disposition|content-type):[ \t]*([^\r\n]*?)[ \t]*$/i.exec(line);
    const key = match?.[1].toLowerCase();
    if (!match || seen.has(key)) malformed("invalid part headers");
    seen.set(key, match[2]);
  }
  const match = /^form-data; name="([^"\r\n]{1,128})"(?:; filename="([^"\r\n]*)")?$/.exec(seen.get("content-disposition") ?? "");
  if (!match) malformed("invalid part headers");
  return { name: match[1], filename: match[2] };
}

// Feed arbitrary chunks, then finish. `fields` maps each name to its bound.
export function multipart(type, fields) {
  const mark = Buffer.from("\r\n--" + boundaryOf(type));
  let total = ROW_LIMIT + (fields.size + 1) * (HEADER_LIMIT + mark.length + 8) + 8;
  for (const max of fields.values()) total += max;
  const files = new Map();
  // The opening delimiter has no preceding line break. Supply one.
  let rest = Buffer.from("\r\n"), state = "open", part = null, row = null, seen = 0;

  function begin(header) {
    const { name, filename } = partHeaders(header);
    if (name === ROW_PART) {
      if (row !== null) malformed("duplicate part");
      if (filename !== undefined) malformed("the row part cannot be a file");
      row = "";
      part = { max: ROW_LIMIT, size: 0, held: Buffer.alloc(0) };
      return;
    }
    if (!fields.has(name)) malformed("unknown upload field");
    if (files.has(name)) malformed("duplicate part");
    if (!uploadName(filename)) malformed("invalid file name");
    files.set(name, null);
    part = { name, filename, max: fields.get(name), size: 0, held: Buffer.alloc(0), hash: createHash("sha256") };
  }
  function append(bytes) {
    if (!bytes.length) return;
    part.size += bytes.length;
    if (part.size > part.max) throw new UploadError(413, part.name ? `${part.name} exceeds ${part.max} bytes` : "row part exceeds 1 MiB");
    // One growing copy. Tiny chunks must not each retain an allocation, and
    // a small slice must not retain a whole network buffer.
    if (part.size > part.held.length) {
      const grown = Buffer.alloc(Math.min(part.max, Math.max(part.size, part.held.length * 2, 1024)));
      part.held.copy(grown, 0, 0, part.size - bytes.length);
      part.held = grown;
    }
    bytes.copy(part.held, part.size - bytes.length);
    part.hash?.update(bytes);
  }
  function end() {
    const bytes = Buffer.from(part.held.subarray(0, part.size));
    if (part.name) files.set(part.name, new Upload(part.filename, part.size, part.hash.digest("hex"), bytes));
    else {
      try { row = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes); }
      catch { malformed("row part must be valid UTF-8"); }
    }
    part = null;
  }

  return {
    push(chunk) {
      seen += chunk.length;
      if (seen > total) throw new UploadError(413, "upload exceeds the declared limits");
      let data = rest.length ? Buffer.concat([rest, chunk]) : chunk;
      for (;;) {
        if (state === "open") {
          if (data.length < mark.length) break;
          if (!data.subarray(0, mark.length).equals(mark)) malformed();
          data = data.subarray(mark.length);
          state = "after";
        } else if (state === "after") {
          if (data.length < 2) break;
          const next = data.toString("latin1", 0, 2);
          if (next !== "\r\n" && next !== "--") malformed();
          data = data.subarray(2);
          state = next === "--" ? "end" : "head";
        } else if (state === "head") {
          const at = data.indexOf("\r\n\r\n");
          if (at > HEADER_LIMIT || (at < 0 && data.length > HEADER_LIMIT + 3)) throw new UploadError(413, "part headers exceed 4096 bytes");
          if (at < 0) break;
          begin(data.subarray(0, at));
          data = data.subarray(at + 4);
          state = "body";
        } else if (state === "body") {
          const at = data.indexOf(mark);
          if (at >= 0) {
            append(data.subarray(0, at));
            end();
            data = data.subarray(at + mark.length);
            state = "after";
            continue;
          }
          // The tail may hold a split delimiter.
          const safe = data.length - mark.length + 1;
          if (safe > 0) { append(data.subarray(0, safe)); data = data.subarray(safe); }
          break;
        } else {
          if (data.length > 2 || !"\r\n".startsWith(data.toString("latin1"))) malformed();
          break;
        }
      }
      rest = Buffer.from(data);
    },
    finish() {
      if (state !== "end" || rest.length === 1) malformed("incomplete multipart body");
      if (row === null) malformed("missing row part");
      return { text: row, files };
    },
  };
}

// Resolve with the checked parts, or null after refusing or losing the peer.
let active = 0;
export function readUpload(req, fields, refuse) {
  return new Promise((resolve) => {
    let parser, done = false, held = false;
    const settle = (value) => {
      if (done) return;
      done = true;
      parser = null; // drop every partial buffer
      if (held) active--;
      resolve(value);
    };
    const reject = (error) => {
      if (done) return;
      refuse(error instanceof UploadError ? error : new UploadError(400, "malformed multipart body"));
      settle(null);
    };
    if (active >= CONCURRENT) return reject(new UploadError(503, "upload service busy"));
    active++;
    held = true;
    try { parser = multipart(req.headers["content-type"], fields); } catch (error) { return reject(error); }
    req.on("data", (chunk) => {
      if (done) return;
      try { parser.push(chunk); } catch (error) { reject(error); }
    });
    req.on("end", () => {
      if (done) return;
      try { settle(parser.finish()); } catch (error) { reject(error); }
    });
    req.on("error", () => settle(null));
    req.on("close", () => settle(null));
  });
}
