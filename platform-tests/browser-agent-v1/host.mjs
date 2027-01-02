// Trusted browser host for the everyday.v2.agent profile.
//
// The checked Wasm functions own initialize, observe, authorize and reduce.
// This module owns everything they cannot: the provider credential, the network
// request, stream framing, Proposal decoding, tool dispatch and cancellation.
// Every script in the same realm shares its trust. Keep untrusted code off the
// page, or put the credential behind a server-side adapter instead.

export const CONTRACT_SCHEMA = "semaprax.browser-agent-contract.v1";
export const REQUEST_SCHEMA = "semaprax.browser-agent-request.v1";
export const PROVIDER_PATH = "/v1/agent/turn";
export const CAPTIONS = Object.freeze(["Working", "Checking"]);

const AGENT_ID = "everyday.v2.agent";
const PROPOSAL_TYPE_ID = `${AGENT_ID}.type.proposal`;
const BUDGET_ID = `${PROPOSAL_TYPE_ID}.budget`;
const URGENT_ID = `${PROPOSAL_TYPE_ID}.urgent`;
const SEQUENCE_ID = `${PROPOSAL_TYPE_ID}.sequence`;
const PROPOSAL_SCHEMA = "semaprax.agent-proposal.v1";
const SCHEMA_DOMAIN = "semaprax.agent-proposal-schema.digest.v1\0";
const TYPE_REVISION_DOMAIN = "semaprax.agent-proposal-type.revision.v1\0";

const TURNS = 2;
const I64_MAX = 9223372036854775807n;
const I64_MIN = -9223372036854775808n;
const U64_MAX = 18446744073709551615n;
// Core Wasm usize is 32 bits. A wider value must never wrap into an allowed one.
const WASM_USIZE_MAX = 4294967295n;
const MAX_CONTRACT_CHARS = 1048576;
const MAX_OBJECTIVE_BYTES = 4096;
const MAX_WIRE_BYTES = 131072;
const MAX_FRAME_BYTES = 32768;
const MAX_CAPTION_FRAMES = 32;
const MAX_REPORTED_TOKENS = 2 ** 40;
const MAX_TIMER_MS = 2147483647;

const OPERATIONS = [
  ["initialize", "deterministic"],
  ["observe", "deterministic"],
  ["propose", "model"],
  ["authorize", "deterministic"],
  ["execute", "effect"],
  ["reduce", "deterministic"],
];
const RUNTIME_FUNCTIONS = ["initialize", "observe", "authorize", "reduce"];
const CANCELLED_CODES = new Set(["cancelled", "navigated", "revoked"]);

const hostFetch = globalThis.fetch.bind(globalThis);
const encoder = new TextEncoder();
const grants = new WeakMap();

/** A fixed code only. It never carries provider text, causes or credentials. */
export class BrowserAgentError extends Error {
  constructor(code) {
    super(`browser agent: ${code}`);
    this.name = "BrowserAgentError";
    this.code = code;
  }
}

function fail(code) {
  throw new BrowserAgentError(code);
}

function requireThat(condition, code) {
  if (!condition) fail(code);
}

function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function exactKeys(value, keys) {
  return isObject(value)
    && Object.keys(value).length === keys.length
    && keys.every((key) => Object.hasOwn(value, key));
}

/** Structural JSON equality. Object key order is ignored, array order is not. */
function sameJson(left, right) {
  if (Array.isArray(left) && Array.isArray(right)) {
    return left.length === right.length
      && left.every((item, index) => sameJson(item, right[index]));
  }
  if (isObject(left) && isObject(right)) {
    const keys = Object.keys(left);
    return exactKeys(right, keys) && keys.every((key) => sameJson(left[key], right[key]));
  }
  return left === right;
}

function isI64(value) {
  return typeof value === "bigint" && value >= I64_MIN && value <= I64_MAX;
}

function isDigest(value) {
  return typeof value === "string" && /^sha256:[0-9a-f]{64}$/.test(value);
}

function isIdentifier(value) {
  return typeof value === "string" && /^[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}$/.test(value);
}

// ---------------------------------------------------------------- grant

function checkedOrigin(origin, loopback) {
  requireThat(typeof origin === "string" && origin.length <= 2048, "invalid_origin");
  let url;
  try {
    url = new URL(origin);
  } catch {
    fail("invalid_origin");
  }
  // Equality rejects user-info, paths, queries, fragments and trailing slashes.
  requireThat(url.origin === origin, "invalid_origin");
  const local = ["127.0.0.1", "localhost", "[::1]"].includes(url.hostname);
  requireThat(local === loopback, "origin_not_granted");
  requireThat(
    url.protocol === "https:" || (loopback && url.protocol === "http:"),
    "origin_not_granted",
  );
  return origin;
}

/**
 * Grants one provider, model and session up to `budget` requests in total.
 * Requests are never refunded, including across runs. The returned object
 * exposes only `revoke`. Leaving the page revokes it too.
 */
export function createProviderGrant(options) {
  requireThat(isObject(options), "invalid_grant");
  const { origin, provider, model, session, budget, credential, loopback = false } = options;
  requireThat(typeof loopback === "boolean", "invalid_grant");
  requireThat(
    isIdentifier(provider) && isIdentifier(model) && isIdentifier(session),
    "invalid_grant",
  );
  requireThat(Number.isInteger(budget) && budget >= 1 && budget <= TURNS, "invalid_budget");
  requireThat(
    typeof credential === "string" && /^[\x21-\x7e]{1,4096}$/.test(credential),
    "invalid_credential",
  );
  const state = {
    origin: checkedOrigin(origin, loopback),
    provider,
    model,
    session,
    credential,
    remaining: budget,
    busy: false,
    revokedCode: null,
    controller: new AbortController(),
  };
  const onPageHide = () => revoke("navigated");
  const revoke = (code) => {
    if (state.revokedCode !== null) return;
    state.revokedCode = code;
    state.credential = null;
    state.remaining = 0;
    globalThis.removeEventListener?.("pagehide", onPageHide);
    state.controller.abort();
  };
  globalThis.addEventListener?.("pagehide", onPageHide);
  const grant = Object.freeze({ revoke: () => revoke("revoked") });
  grants.set(grant, state);
  return grant;
}

// ------------------------------------------------------------- contract

function expectedShape() {
  return {
    kind: "record",
    fields: [
      {
        stable_id: BUDGET_ID,
        representation: "i64",
        minimum: I64_MIN.toString(),
        maximum: I64_MAX.toString(),
      },
      { stable_id: URGENT_ID, representation: "bool" },
      {
        stable_id: SEQUENCE_ID,
        representation: "u64",
        minimum: "0",
        maximum: U64_MAX.toString(),
      },
    ],
  };
}

function expectedStructured(digest) {
  return {
    $schema: "https://json-schema.org/draft/2020-12/schema",
    additionalProperties: false,
    properties: {
      agent_id: { const: AGENT_ID },
      proposal_schema_digest: { const: digest },
      schema: { const: PROPOSAL_SCHEMA },
      value: {
        additionalProperties: false,
        properties: {
          fields: {
            additionalProperties: false,
            properties: {
              [BUDGET_ID]: { pattern: "^(0|-[1-9][0-9]*|[1-9][0-9]*)$", type: "string" },
              [URGENT_ID]: { type: "boolean" },
              [SEQUENCE_ID]: { pattern: "^(0|[1-9][0-9]*)$", type: "string" },
            },
            required: [BUDGET_ID, URGENT_ID, SEQUENCE_ID],
            type: "object",
          },
        },
        required: ["fields"],
        type: "object",
      },
    },
    required: ["schema", "agent_id", "proposal_schema_digest", "value"],
    type: "object",
  };
}

/** Rebuilds the compiler's canonical key order, so input key order is irrelevant. */
function canonicalProposalSchema(proposal) {
  return {
    schema: "semaprax.agent-proposal-schema.v1",
    agent_id: AGENT_ID,
    proposal_type_id: PROPOSAL_TYPE_ID,
    proposal_type_revision: proposal.proposal_type_revision,
    shape: expectedShape(),
    wire: {
      proposal_schema: PROPOSAL_SCHEMA,
      closed_objects: true,
      key_order: "declaration_order",
      exact_integer_encoding: "decimal_string",
      max_proposal_bytes: 65536,
    },
    nonclaims: proposal.nonclaims,
  };
}

function checkContract(input) {
  const code = "invalid_contract";
  let contract;
  try {
    const text = JSON.stringify(input);
    requireThat(typeof text === "string" && text.length <= MAX_CONTRACT_CHARS, code);
    contract = JSON.parse(text);
  } catch {
    fail(code);
  }
  requireThat(exactKeys(contract, ["schema", "definition", "proposal", "structured"]), code);
  requireThat(contract.schema === CONTRACT_SCHEMA, code);

  const { definition, proposal, structured } = contract;
  requireThat(
    exactKeys(definition, ["schema", "agent_id", "types", "operations", "runtime_v1"])
      && definition.schema === "semaprax.agent-definition.v1"
      && definition.agent_id === AGENT_ID
      && Array.isArray(definition.types),
    code,
  );
  const proposalRoles = definition.types.filter((row) => row?.role === "proposal");
  requireThat(
    proposalRoles.length === 1 && proposalRoles[0].stable_id === PROPOSAL_TYPE_ID,
    code,
  );
  requireThat(
    sameJson(
      definition.operations,
      OPERATIONS.map(([role, kind]) => ({ role, stable_id: `${AGENT_ID}.fn.${role}`, kind })),
    ),
    code,
  );

  requireThat(
    isObject(proposal)
      && isDigest(proposal.proposal_type_revision)
      && Array.isArray(proposal.nonclaims)
      && proposal.nonclaims.every((item) => typeof item === "string"),
    code,
  );
  const canonicalSchema = canonicalProposalSchema(proposal);
  requireThat(sameJson(proposal, canonicalSchema), code);
  const digest = structured?.properties?.proposal_schema_digest?.const;
  requireThat(isDigest(digest) && sameJson(structured, expectedStructured(digest)), code);

  const runtime = definition.runtime_v1;
  requireThat(exactKeys(runtime, ["models", "tools", "policy", "limits"]), code);
  const { models, tools, policy, limits } = runtime;
  requireThat(
    Array.isArray(models) && Array.isArray(tools) && isObject(policy) && isObject(limits),
    code,
  );
  for (const key of [
    "allowed_provider_ids", "allowed_model_ids", "allowed_tool_ids", "granted_capabilities",
  ]) {
    requireThat(Array.isArray(policy[key]), code);
  }
  for (const key of [
    "max_turns", "max_provider_attempts", "max_elapsed_ms", "max_provider_request_bytes",
    "max_provider_response_bytes", "max_stream_chunks", "max_total_provider_input_bytes",
    "max_total_provider_output_bytes", "max_reported_model_input_tokens",
    "max_reported_model_output_tokens", "max_tool_calls", "max_tool_result_bytes",
  ]) {
    requireThat(Number.isSafeInteger(limits[key]) && limits[key] >= 0, code);
  }
  return { digest, canonicalSchema, structured, models, tools, policy, limits };
}

async function domainDigest(domain, text) {
  const bytes = encoder.encode(domain + text);
  const hash = new Uint8Array(await globalThis.crypto.subtle.digest("SHA-256", bytes));
  return `sha256:${Array.from(hash, (byte) => byte.toString(16).padStart(2, "0")).join("")}`;
}

/** Recomputes both compiler digests, so an edited contract is refused. */
async function verifyContractDigests(contract) {
  const { canonicalSchema, digest } = contract;
  const revision = await domainDigest(TYPE_REVISION_DOMAIN, JSON.stringify({
    proposal_type_id: PROPOSAL_TYPE_ID,
    shape: canonicalSchema.shape,
  }));
  requireThat(revision === canonicalSchema.proposal_type_revision, "contract_digest_mismatch");
  const actual = await domainDigest(SCHEMA_DOMAIN, `${JSON.stringify(canonicalSchema)}\n`);
  requireThat(actual === digest, "contract_digest_mismatch");
}

function checkSelection(contract, state) {
  const { models, policy } = contract;
  requireThat(policy.allowed_provider_ids.includes(state.provider), "provider_not_allowed");
  requireThat(policy.allowed_model_ids.includes(state.model), "model_not_allowed");
  const rows = models.filter(
    (row) => row?.provider_id === state.provider && row?.model_id === state.model,
  );
  requireThat(rows.length === 1, "model_not_allowed");
  // This host does not account for money, so it refuses a model with a price.
  requireThat(
    rows[0].input_usd_microunits_per_million_tokens === 0
      && rows[0].output_usd_microunits_per_million_tokens === 0,
    "priced_model_unsupported",
  );
}

function checkTool(contract) {
  const { tools, policy } = contract;
  const rows = tools.filter((row) => policy.allowed_tool_ids.includes(row?.tool_id));
  requireThat(
    rows.length === 1
      && policy.allowed_tool_ids.length === 1
      && Array.isArray(rows[0].required_capabilities)
      && rows[0].required_capabilities.every((item) => policy.granted_capabilities.includes(item)),
    "tool_denied",
  );
  return rows[0].tool_id;
}

// ------------------------------------------------------------- proposal

function exactInteger(text, minimum, maximum) {
  // 20 characters hold every i64 and u64, and bound the BigInt conversion.
  requireThat(
    typeof text === "string" && text.length <= 20 && /^(0|-?[1-9][0-9]*)$/.test(text),
    "proposal_invariant",
  );
  const value = BigInt(text);
  requireThat(value >= minimum && value <= maximum, "proposal_invariant");
  return value;
}

/** Matches src/agent_proposal/decode.rs for this record, including byte equality. */
function decodeProposal(source, digest) {
  requireThat(encoder.encode(source).length <= 65536, "proposal_invariant");
  requireThat(source.endsWith("\n"), "proposal_malformed");
  let document;
  try {
    document = JSON.parse(source.slice(0, -1));
  } catch {
    fail("proposal_malformed");
  }
  requireThat(
    exactKeys(document, ["schema", "agent_id", "proposal_schema_digest", "value"])
      && document.schema === PROPOSAL_SCHEMA
      && exactKeys(document.value, ["fields"])
      && isObject(document.value.fields),
    "proposal_malformed",
  );
  requireThat(
    document.agent_id === AGENT_ID && document.proposal_schema_digest === digest,
    "proposal_invariant",
  );
  const { fields } = document.value;
  requireThat(exactKeys(fields, [BUDGET_ID, URGENT_ID, SEQUENCE_ID]), "proposal_invariant");
  const budget = exactInteger(fields[BUDGET_ID], I64_MIN, I64_MAX);
  const urgent = fields[URGENT_ID];
  requireThat(typeof urgent === "boolean", "proposal_invariant");
  const sequence = exactInteger(fields[SEQUENCE_ID], 0n, U64_MAX);
  const canonical = `${JSON.stringify({
    schema: PROPOSAL_SCHEMA,
    agent_id: AGENT_ID,
    proposal_schema_digest: digest,
    value: {
      fields: {
        [BUDGET_ID]: budget.toString(),
        [URGENT_ID]: urgent,
        [SEQUENCE_ID]: sequence.toString(),
      },
    },
  })}\n`;
  // Also refuses duplicate keys, reordered keys, whitespace and a BOM.
  requireThat(canonical === source, "proposal_malformed");
  return Object.freeze({ budget, urgent, sequence });
}

// ------------------------------------------------------- run lifecycle

/** One run's cancellation state. The first stop code wins. */
function createRunContext(state, signal, maxElapsedMs) {
  const controller = new AbortController();
  const deadline = performance.now() + maxElapsedMs;
  let code = null;
  const stop = (reason) => {
    if (code !== null) return;
    code = reason;
    controller.abort();
  };
  const onCaller = () => stop("cancelled");
  const onGrant = () => stop(state.revokedCode);
  const timer = setTimeout(
    () => stop("deadline_exceeded"),
    Math.min(maxElapsedMs, MAX_TIMER_MS),
  );
  signal?.addEventListener("abort", onCaller, { once: true });
  state.controller.signal.addEventListener("abort", onGrant, { once: true });
  if (signal?.aborted) onCaller();
  if (state.revokedCode !== null) onGrant();

  const check = () => {
    if (code === null && performance.now() >= deadline) stop("deadline_exceeded");
    if (code !== null) fail(code);
  };
  /** Runs `work` now, and stops waiting for it as soon as the run stops. */
  const guard = async (work, failureCode) => {
    check();
    let onAbort;
    const stopped = new Promise((_, reject) => {
      onAbort = () => reject(new BrowserAgentError(code));
      controller.signal.addEventListener("abort", onAbort, { once: true });
    });
    try {
      const result = await Promise.race([(async () => work())(), stopped]);
      check();
      return result;
    } catch (error) {
      check();
      if (failureCode === null && error instanceof BrowserAgentError) throw error;
      return fail(failureCode ?? "host_failed");
    } finally {
      controller.signal.removeEventListener("abort", onAbort);
    }
  };
  const close = () => {
    clearTimeout(timer);
    signal?.removeEventListener("abort", onCaller);
    state.controller.signal.removeEventListener("abort", onGrant);
    stop("closed");
  };
  return { signal: controller.signal, stop, check, guard, close };
}

// -------------------------------------------------------------- stream

function checkedUsage(usage) {
  if (usage === null) return null;
  const count = (value) => Number.isSafeInteger(value) && value >= 0 && value <= MAX_REPORTED_TOKENS;
  requireThat(
    exactKeys(usage, ["input", "output", "cached"])
      && count(usage.input)
      && count(usage.output)
      && (usage.cached === null || count(usage.cached)),
    "stream_malformed",
  );
  return usage;
}

function parseFrame(bytes) {
  let frame;
  try {
    const text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    frame = JSON.parse(text);
  } catch {
    fail("stream_malformed");
  }
  if (frame?.kind === "caption" || frame?.kind === "delta") {
    requireThat(
      exactKeys(frame, ["kind", "text"]) && typeof frame.text === "string",
      "stream_malformed",
    );
  } else {
    requireThat(
      frame?.kind === "complete"
        && exactKeys(frame, ["kind", "proposal", "usage"])
        && typeof frame.proposal === "string",
      "stream_malformed",
    );
  }
  return frame;
}

/**
 * Reads one settled Proposal document. The next network read waits for the
 * caption callback, so a slow display applies backpressure.
 */
async function readProposal({ ctx, body, limits, attempt, metric, started, onCaption }) {
  const reader = body.getReader();
  const pending = new Uint8Array(MAX_FRAME_BYTES);
  let pendingLength = 0;
  let wireBytes = 0;
  let captions = 0;
  let deltas = 0;
  let proposalBytes = 0;
  let proposal = "";
  let settled = false;

  const accept = async (frame) => {
    requireThat(!settled, "frame_after_settlement");
    if (frame.kind === "complete") {
      // Record the charge before any check that can refuse the turn.
      const usage = checkedUsage(frame.usage);
      if (usage !== null) {
        Object.assign(attempt, {
          status: "observed",
          input: usage.input,
          output: usage.output,
          cached: usage.cached,
        });
      }
      requireThat(frame.proposal === proposal, "settlement_mismatch");
      settled = true;
      return;
    }
    if (frame.kind === "caption") {
      captions += 1;
      requireThat(captions <= MAX_CAPTION_FRAMES, "stream_limit");
      // Show the host's own string, never the provider's.
      const caption = CAPTIONS.find((item) => item === frame.text);
      requireThat(caption !== undefined, "caption_refused");
      metric.firstUpdateMs ??= performance.now() - started;
      if (onCaption) await ctx.guard(() => onCaption(caption), "caption_failed");
      return;
    }
    deltas += 1;
    proposalBytes += encoder.encode(frame.text).length;
    requireThat(
      deltas <= limits.max_stream_chunks && proposalBytes <= limits.max_provider_response_bytes,
      "stream_limit",
    );
    metric.firstUpdateMs ??= performance.now() - started;
    proposal += frame.text;
  };

  try {
    for (;;) {
      const { done, value } = await ctx.guard(() => reader.read(), "transport_failed");
      if (done) break;
      wireBytes += value.length;
      requireThat(wireBytes <= MAX_WIRE_BYTES, "stream_limit");
      let offset = 0;
      while (offset < value.length) {
        const newline = value.indexOf(10, offset);
        const end = newline === -1 ? value.length : newline;
        requireThat(pendingLength + end - offset <= MAX_FRAME_BYTES, "stream_limit");
        pending.set(value.subarray(offset, end), pendingLength);
        pendingLength += end - offset;
        offset = end + 1;
        if (newline !== -1) {
          const line = pending.slice(0, pendingLength);
          pendingLength = 0;
          await accept(parseFrame(line));
        }
      }
    }
    requireThat(pendingLength === 0 && settled, "stream_incomplete");
    return { proposal, proposalBytes };
  } finally {
    // Stops local reading only. The provider may still finish and charge.
    reader.cancel().catch(() => {});
  }
}

async function requestProposal({ ctx, state, limits, request, totals, usage, metrics, onCaption }) {
  const body = encoder.encode(JSON.stringify(request));
  requireThat(
    body.length <= limits.max_provider_request_bytes
      && totals.input + body.length <= limits.max_total_provider_input_bytes,
    "request_limit",
  );
  ctx.check();
  requireThat(
    state.remaining > 0 && usage.length < limits.max_provider_attempts,
    "budget_exhausted",
  );

  const endpoint = `${state.origin}${PROVIDER_PATH}`;
  const attempt = {
    turn: request.turn, status: "unknown", input: null, output: null, cached: null,
  };
  const metric = { turn: request.turn, firstUpdateMs: null, settledMs: null };
  state.remaining -= 1;
  totals.input += body.length;
  usage.push(attempt);
  metrics.push(metric);
  const started = performance.now();
  const response = await ctx.guard(() => hostFetch(endpoint, {
    method: "POST",
    mode: "cors",
    credentials: "omit",
    cache: "no-store",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal: ctx.signal,
    headers: {
      accept: "application/x-ndjson",
      authorization: `Bearer ${state.credential}`,
      "content-type": "application/json",
    },
    body,
  }), "transport_failed");
  const contentType = response.headers.get("content-type") ?? "";
  if (
    response.status !== 200
    || response.redirected
    || response.url !== endpoint
    || response.body === null
    || !/^application\/x-ndjson(?:\s*;\s*charset=utf-8)?$/i.test(contentType)
  ) {
    response.body?.cancel().catch(() => {});
    fail("response_refused");
  }
  const result = await readProposal({
    ctx, body: response.body, limits, attempt, metric, started, onCaption,
  });
  metric.settledMs = performance.now() - started;
  totals.output += result.proposalBytes;
  requireThat(totals.output <= limits.max_total_provider_output_bytes, "stream_limit");
  const observed = summarizeUsage(usage);
  requireThat(
    observed.input <= limits.max_reported_model_input_tokens
      && observed.output <= limits.max_reported_model_output_tokens,
    "usage_limit",
  );
  return result.proposal;
}

/** Totals cover observed attempts only. The unknown counts say what is missing. */
function summarizeUsage(attempts) {
  const observed = attempts.filter((item) => item.status === "observed");
  const sum = (key) => observed.reduce((total, item) => total + (item[key] ?? 0), 0);
  return {
    requests: attempts.length,
    input: sum("input"),
    output: sum("output"),
    cached: sum("cached"),
    unknownAttempts: attempts.length - observed.length,
    unknownCachedAttempts: attempts.filter((item) => item.cached === null).length,
    attempts: attempts.map((item) => ({ ...item })),
  };
}

// --------------------------------------------------------------- agent

function checkTask(task) {
  requireThat(
    isObject(task)
      && task.objective instanceof Uint8Array
      && task.objective.length <= MAX_OBJECTIVE_BYTES
      && isI64(task.budget)
      && task.budget >= 0n,
    "invalid_task",
  );
  const objective = new Uint8Array(task.objective);
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(objective);
  } catch {
    fail("invalid_task");
  }
  return { objective, text, budget: task.budget };
}

function checkOutcome(outcome, maxBytes) {
  requireThat(
    exactKeys(outcome, ["value", "status"])
      && outcome.value instanceof Uint8Array
      && outcome.value.length <= maxBytes
      && isI64(outcome.status),
    "tool_result_refused",
  );
  return { value: new Uint8Array(outcome.value), status: outcome.status };
}

/**
 * Creates a reusable agent. Configuration errors throw BrowserAgentError.
 * `run` never rejects: every refusal resolves with a code and the usage so far.
 */
export function createAgent(options) {
  requireThat(isObject(options), "invalid_agent");
  const { runtime: runtimeInput, contract: contractInput, grant, tools = [], onCaption } = options;
  const state = isObject(grant) ? grants.get(grant) : undefined;
  requireThat(state !== undefined, "missing_grant");
  const contract = checkContract(contractInput);
  checkSelection(contract, state);
  const { limits } = contract;
  requireThat(
    RUNTIME_FUNCTIONS.every((name) => typeof runtimeInput?.[name] === "function"),
    "invalid_runtime",
  );
  const runtime = Object.fromEntries(
    RUNTIME_FUNCTIONS.map((name) => [name, runtimeInput[name].bind(runtimeInput)]),
  );
  requireThat(
    Array.isArray(tools) && tools.length <= 1 && tools.every((tool) => typeof tool === "function"),
    "invalid_tools",
  );
  requireThat(onCaption === undefined || typeof onCaption === "function", "invalid_agent");
  const tool = tools[0];
  let active = null;

  async function execute(ctx, task, record) {
    const pure = (name, ...args) => ctx.guard(() => runtime[name](...args), "runtime_failed");
    const { text, budget } = task;
    // A fresh copy per call keeps a callee from changing retained state.
    const objective = () => new Uint8Array(task.objective);

    await ctx.guard(() => verifyContractDigests(contract), null);
    const totals = { input: 0, output: 0 };
    let previous = null;
    let epoch = await pure("initialize", objective(), budget);
    requireThat(epoch === 1n, "lifecycle_mismatch");

    for (let turn = 1; turn <= TURNS; turn += 1) {
      requireThat(turn <= limits.max_turns, "turn_limit");
      const observed = await pure("observe", objective(), budget, epoch);
      requireThat(observed === epoch, "lifecycle_mismatch");

      const source = await requestProposal({
        ctx,
        state,
        limits,
        totals,
        usage: record.usage,
        metrics: record.metrics,
        onCaption,
        request: {
          schema: REQUEST_SCHEMA,
          session: state.session,
          provider: state.provider,
          model: state.model,
          turn,
          task: { objective: text, budget: budget.toString() },
          observation: { budget: budget.toString(), epoch: epoch.toString() },
          previous_outcome: previous && {
            value_base64: btoa(String.fromCharCode(...previous.value)),
            status: previous.status.toString(),
          },
          response_schema: contract.structured,
        },
      });
      const proposal = decodeProposal(source, contract.digest);
      const decision = { turn, epoch, proposal, granted: null, step: null };
      record.decisions.push(decision);
      requireThat(proposal.sequence <= WASM_USIZE_MAX, "sequence_unrepresentable");
      const args = [proposal.budget, proposal.urgent, proposal.sequence];

      const granted = await pure("authorize", objective(), budget, epoch, ...args);
      decision.granted = granted;
      requireThat(granted !== -1n, "authorization_denied");
      requireThat(
        granted === proposal.budget && granted >= 0n && granted <= budget,
        "authorization_mismatch",
      );

      requireThat(record.toolDispatches < limits.max_tool_calls, "tool_limit");
      const call = Object.freeze({
        toolId: record.toolId, arguments: Object.freeze({ query: granted }), turn,
      });
      const result = await ctx.guard(() => {
        record.toolDispatches += 1;
        return tool(call, { signal: ctx.signal });
      }, "tool_failed");
      const outcome = checkOutcome(result, limits.max_tool_result_bytes);

      const step = await pure(
        "reduce", objective(), budget, epoch, ...args, new Uint8Array(outcome.value), outcome.status,
      );
      decision.step = step;
      if (turn < TURNS) {
        requireThat(step === 2n, "lifecycle_mismatch");
        epoch += 1n;
        previous = outcome;
      } else {
        requireThat(step === 0n, "lifecycle_mismatch");
        ctx.check();
        record.result = { summary: outcome.value, status: outcome.status };
      }
    }
  }

  async function run(taskInput, { signal } = {}) {
    const record = {
      usage: [], metrics: [], decisions: [], toolDispatches: 0, toolId: null, result: null,
    };
    let ctx = null;
    let code = "ok";
    try {
      const task = checkTask(taskInput);
      requireThat(signal === undefined || signal instanceof AbortSignal, "invalid_signal");
      requireThat(tool !== undefined, "missing_tool_grant");
      record.toolId = checkTool(contract);
      requireThat(!state.busy, "busy");
      state.busy = true;
      ctx = createRunContext(state, signal, limits.max_elapsed_ms);
      active = ctx;
      await execute(ctx, task, record);
    } catch (error) {
      code = error instanceof BrowserAgentError ? error.code : "host_failed";
      record.result = null;
    } finally {
      if (ctx !== null) {
        ctx.close();
        state.busy = false;
        active = null;
      }
    }
    let status = "refused";
    if (code === "ok") status = "completed";
    else if (CANCELLED_CODES.has(code)) status = "cancelled";
    return {
      status,
      code,
      result: record.result,
      decisions: record.decisions,
      toolDispatches: record.toolDispatches,
      usage: summarizeUsage(record.usage),
      metrics: record.metrics,
    };
  }

  return Object.freeze({
    run,
    /** Stops the active run. A tool that already started may still finish. */
    cancel: () => active?.stop("cancelled"),
  });
}
