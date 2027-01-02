import { createHash } from "node:crypto";

const DIMENSION = 32;
const MAX_TEXT_BYTES = 2048;

function checkText(text) {
  if (typeof text !== "string" || Buffer.byteLength(text, "utf8") > MAX_TEXT_BYTES) {
    throw new TypeError("text must be a string of at most 2048 UTF-8 bytes");
  }
}

// A bucket counts all occurrences of its tokens, including hash collisions.
function bucketCounts(text) {
  checkText(text);
  const counts = Array(DIMENSION).fill(0);
  const tokens = text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
  for (const token of tokens) {
    const bucket = createHash("sha256").update(token, "utf8").digest()[0] % DIMENSION;
    counts[bucket] += 1;
  }
  return counts;
}

export function fit(texts) {
  if (!Array.isArray(texts) || texts.length < 1 || texts.length > 64) {
    throw new TypeError("training corpus must contain 1 to 64 strings");
  }
  const frequencies = Array(DIMENSION).fill(0);
  for (const text of texts) {
    const counts = bucketCounts(text);
    for (let i = 0; i < DIMENSION; i += 1) {
      if (counts[i] > 0) frequencies[i] += 1;
    }
  }
  const weights = frequencies.map((frequency) =>
    Math.log((1 + texts.length) / (1 + frequency)) + 1,
  );
  const digest = createHash("sha256").update(JSON.stringify(weights), "utf8").digest("hex");
  const revision = `tfidf-v1:${digest}`;

  return Object.freeze({
    revision,
    dimension: DIMENSION,
    embed(text) {
      return bucketCounts(text).map((count, i) =>
        count === 0 ? 0 : (1 + Math.log(count)) * weights[i],
      );
    },
  });
}
