// What `file_read_text` and `file_status` find: the option `files`, the contents of
// each file, a Uint8Array or a string, by its path. The program reaches no other file.
// Without the option it has the provider `fileReadText`, or may read nothing.
function createProgramFiles(options, encoder) {
  const { files, fileReadText } = options;
  // The paths of `file_read_text` in the other engines.
  const names = path => path !== "" && !/[\0\\:]|\p{Surrogate}/u.test(path) && encoder.encode(path).length <= 4096
    && !path.split("/").some(part => part === "" || part === "." || part === "..");
  const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
  let provider = fileReadText;
  if (files !== undefined) {
    if (fileReadText !== undefined) throw new TypeError("SEMAPRAX options files and fileReadText exclude each other");
    if (files === null || typeof files !== "object" || Symbol.iterator in files) {
      throw new TypeError("SEMAPRAX option files is not an object of files by path");
    }
    const contents = new Map(), directories = new Set();
    const parents = path => path.split("/").slice(0, -1).map((_, last, parts) => parts.slice(0, last + 1).join("/"));
    for (const [path, file] of Object.entries(files)) {
      if (!names(path)) throw new TypeError(`SEMAPRAX option files has a path that no program reads: ${JSON.stringify(path)}`);
      if (typeof file !== "string" && !(file instanceof Uint8Array)) {
        throw new TypeError(`SEMAPRAX option files has no Uint8Array or string for ${JSON.stringify(path)}`);
      }
      // A lone surrogate has no UTF-8.
      if (typeof file === "string" && /\p{Surrogate}/u.test(file)) throw new TypeError("SEMAPRAX program input is not well-formed Unicode");
      contents.set(path, typeof file === "string" ? encoder.encode(file) : new Uint8Array(file));
      for (const parent of parents(path)) directories.add(parent);
    }
    provider = Object.freeze({
      read(name) {
        const path = decoder.decode(name), bytes = contents.get(path);
        if (bytes !== undefined) return { ok: true, bytes };
        // A directory is no regular file, and nothing is below a file.
        const irregular = directories.has(path) || parents(path).some(parent => contents.has(parent));
        return { ok: false, code: irregular ? 7 : 2 };
      },
    });
  }
  return Object.freeze({
    provider,
    // What a read of `path` would meet: zero, or its code.
    status(path) {
      if (!names(decoder.decode(path))) return 1n;
      const { ok, bytes, code } = provider.read(path.slice(), 1048576);
      if (ok) return bytes.length > 1048576 ? 4n : 0n;
      if (!Number.isInteger(code) || code < 1 || code > 7) throw new TypeError("SEMAPRAX file text provider status invariant");
      return BigInt(code);
    },
  });
}
