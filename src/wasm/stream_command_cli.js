#!/usr/bin/env node
// Runs the command of this package as the native build does: chunks of standard
// input, both outputs after success, and exit status 2 with one sentence otherwise,
// above the language status that ended the command, if one did.
import { readFileSync, readSync, writeSync } from "node:fs";
import { argv } from "node:process";
import { fileURLToPath } from "node:url";
import { instantiateBytes, semanticStatus } from "./semaprax.js";

const RESULT = "__SEMAPRAX_COMMAND_RESULT__";
const pause = new Int32Array(new SharedArrayBuffer(4));
const attempt = operation => {
  for (;;) {
    try { return operation(); } catch (error) {
      // A pipe that another process made non-blocking.
      if (error?.code !== "EAGAIN") throw error;
      Atomics.wait(pause, 0, 0, 5);
    }
  }
};
let ended = false;
// Fills the buffer unless the input ends, as `fread` does.
const stdin = buffer => {
  let length = 0;
  while (!ended && length < buffer.length) {
    let count = 0;
    try {
      count = attempt(() => readSync(0, buffer, length, buffer.length - length, null));
    } catch (error) {
      // How Windows reports the end of a pipe.
      if (error?.code !== "EOF") throw error;
    }
    ended = count === 0;
    length += count;
  }
  return length;
};
const write = (fd, bytes) => {
  for (let at = 0; at < bytes.length;) {
    at += attempt(() => writeSync(fd, bytes, at, bytes.length - at));
  }
};

try {
  const bytes = new Uint8Array(readFileSync(fileURLToPath(new URL("./app.wasm", import.meta.url))));
  const { instance, output } = await instantiateBytes(bytes, { args: argv.slice(2), stdin });
  const value = instance.exports.semaprax_main();
  const status = RESULT === "bool" ? 1n - value : value;
  if (status < 0n || status > 255n) throw new RangeError("exit status");
  const { stdout, stderr } = output();
  write(2, stderr);
  write(1, stdout);
  process.exitCode = Number(status);
} catch (error) {
  const status = semanticStatus(error);
  const reason = status === null
    ? ""
    : `  language status ${status.schema}/${status.domain_id}/${status.code}\n`;
  try { write(2, new TextEncoder().encode(`SEMAPRAX language command failed\n${reason}`)); } catch {}
  process.exitCode = 2;
}
