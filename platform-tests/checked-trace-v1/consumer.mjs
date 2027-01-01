// Independent reader for checked trace batches. It shares no code with trace.mjs.
//   node consumer.mjs [--remote-parent] < batches.ndjson
// Each input line is one published batch: a JSON array of finished span records.
// Prints the reconstructed trees, or exits 1 with the first violation.
// --remote-parent accepts a parent span that is absent from the input.
import { readFileSync } from "node:fs";

const MAX_BYTES = 1024 * 1024;
const MAX_SPANS = 4096;
const MAX_U64 = (1n << 64n) - 1n;
const SPAN_FIELDS = [
  "traceId", "spanId", "parentSpanId", "name", "startTimeUnixNano", "endTimeUnixNano", "status", "events",
];
// The only parent each span name may have. null means it starts a local tree.
const PARENT_NAME = new Map([
  ["browser.action", null],
  ["service.request", "browser.action"],
  ["service.work", "service.request"],
]);
const STATUSES = ["ok", "error", "cancelled"];
const EVENTS = ["accepted", "done"];

function check(condition, message) {
  if (!condition) throw new Error(message);
}

function checkFields(value, fields, label) {
  check(value !== null && typeof value === "object" && !Array.isArray(value), `${label}: not an object`);
  const actual = Object.keys(value).sort().join();
  check(actual === [...fields].sort().join(), `${label}: unexpected or missing fields`);
}

function checkId(value, digits, label) {
  check(typeof value === "string" && value.length === digits && /^[0-9a-f]+$/.test(value), `${label}: malformed`);
  check(!/^0+$/.test(value), `${label}: all zero`);
}

function time(value, label) {
  check(typeof value === "string" && /^(0|[1-9][0-9]{0,19})$/.test(value), `${label}: not decimal nanoseconds`);
  const result = BigInt(value);
  check(result <= MAX_U64, `${label}: exceeds 64 bits`);
  return result;
}

function readSpan(record, label) {
  checkFields(record, SPAN_FIELDS, label);
  checkId(record.traceId, 32, `${label}.traceId`);
  checkId(record.spanId, 16, `${label}.spanId`);
  if (record.parentSpanId !== null) checkId(record.parentSpanId, 16, `${label}.parentSpanId`);
  check(PARENT_NAME.has(record.name), `${label}: unknown span name`);
  check(STATUSES.includes(record.status), `${label}: unknown status`);
  const start = time(record.startTimeUnixNano, `${label}.start`);
  const end = time(record.endTimeUnixNano, `${label}.end`);
  check(start <= end, `${label}: ends before it starts`);
  check(Array.isArray(record.events), `${label}: events is not an array`);
  const events = record.events.map((event, index) => {
    checkFields(event, ["name", "count"], `${label}.events[${index}]`);
    check(EVENTS.includes(event.name), `${label}: unknown event name`);
    check(Number.isSafeInteger(event.count) && event.count >= 0, `${label}: event count is not an integer`);
    return { name: event.name, count: event.count };
  });
  return { record, start, end, events, children: [] };
}

function decode(text, remoteParent) {
  const lines = text.split("\n").filter((line) => line !== "");
  const spans = new Map();
  lines.forEach((line, batch) => {
    const records = JSON.parse(line);
    check(Array.isArray(records), `batch ${batch}: not an array`);
    // JSON.parse keeps only the last of two equal keys, which could hide a field.
    check(JSON.stringify(records) === line, `batch ${batch}: not compact JSON with unique fields`);
    records.forEach((record, index) => {
      const span = readSpan(record, `batch ${batch} span ${index}`);
      const key = `${record.traceId}:${record.spanId}`;
      check(!spans.has(key), `span ${record.spanId} was published twice`);
      spans.set(key, span);
      check(spans.size <= MAX_SPANS, "too many spans");
    });
  });

  const roots = [];
  for (const span of spans.values()) {
    const { traceId, parentSpanId, spanId, name } = span.record;
    const parentName = PARENT_NAME.get(name);
    if (parentSpanId === null) {
      check(parentName === null, `${name} ${spanId} has no parent`);
      roots.push(span);
      continue;
    }
    const parent = spans.get(`${traceId}:${parentSpanId}`);
    if (!parent) {
      check(remoteParent && name !== "service.work", `parent ${parentSpanId} of ${name} is missing`);
      roots.push(span);
      continue;
    }
    check(parent.record.name === parentName, `${name} cannot be a child of ${parent.record.name}`);
    // Only these two spans share a clock. Browser and service clocks may differ.
    if (name === "service.work") {
      check(parent.start <= span.start && span.end <= parent.end, `${name} ${spanId} is outside its parent`);
    }
    parent.children.push(span);
  }

  const view = ({ record, start, end, events, children }) => ({
    name: record.name,
    spanId: record.spanId,
    parentSpanId: record.parentSpanId,
    status: record.status,
    durationNano: String(end - start),
    events,
    children: children.map(view),
  });
  return {
    schema: "semaprax.checked-trace-tree.v1",
    batches: lines.length,
    spans: spans.size,
    traces: roots.map((root) => ({ traceId: root.record.traceId, root: view(root) })),
  };
}

try {
  const options = process.argv.slice(2);
  check(options.every((option) => option === "--remote-parent"), "usage: node consumer.mjs [--remote-parent] < batches.ndjson");
  const bytes = readFileSync(0);
  check(bytes.length <= MAX_BYTES, "input is too large");
  const text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  process.stdout.write(`${JSON.stringify(decode(text, options.length > 0))}\n`);
} catch (error) {
  process.stderr.write(`trace refused: ${error.message}\n`);
  process.exitCode = 1;
}
