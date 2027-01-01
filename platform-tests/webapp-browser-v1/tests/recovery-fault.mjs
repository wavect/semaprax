// Preloaded only in the test child. Let the real snapshot rename finish,
// then fail the first mirror rename after each successful publication.
import fs from "node:fs";
import { basename } from "node:path";

const rename = fs.renameSync;
let published = false;
fs.renameSync = (from, to) => {
  if (published && basename(to) === "db.json") {
    published = false;
    throw new Error("test mirror rename failed");
  }
  rename(from, to);
  if (basename(to) === "state.json") published = true;
};
