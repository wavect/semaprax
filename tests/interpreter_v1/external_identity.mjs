// Produce independent, offline verification vectors. Each invocation uses
// fresh throwaway keys. Only public key bytes and signed test data leave Node.
// To replace a corpus, redirect stdout into external_identity.json and run
// the interpreter_v1 external_identity tests. No key files are read or written.
import { generateKeyPairSync, sign, verify } from "node:crypto";

const a = generateKeyPairSync("ed25519");
const b = generateKeyPairSync("ed25519");
function publicBytes(pair) {
  const { x } = pair.publicKey.export({ format: "jwk" });
  return [...Buffer.from(x, "base64url")];
}

const header = { alg: "Ed25519", typ: "semaprax-id+jwt", kid: "a" };
const claims = { iss: "https://id.example", sub: "alice", aud: "support", exp: 200, iat: 80, nbf: 100 };

function encoded(value) {
  const text = typeof value === "string" ? value : JSON.stringify(value);
  return Buffer.from(text).toString("base64url");
}

function issue(h = header, c = claims, pair = a) {
  const input = encoded(h) + "." + encoded(c);
  const bytes = Buffer.from(input);
  const signature = sign(null, bytes, pair.privateKey);
  if (!verify(null, bytes, pair.publicKey, signature)) throw Error("fixture signing failed");
  return input + "." + signature.toString("base64url");
}

const tokens = {
  good: issue(),
  rotated: issue({ ...header, kid: "b" }, claims, b),
  denied: issue(header, { ...claims, sub: "bob" }),
  no_nbf: issue(header, { ...claims, nbf: undefined }),
  issuer: issue(header, { ...claims, iss: "https://other.example" }),
  audience: issue(header, { ...claims, aud: "another-service" }),
  type: issue({ ...header, typ: "other+jwt" }),
  alg: issue({ ...header, alg: "EdDSA" }),
  unknown_kid: issue({ ...header, kid: "missing" }),
  missing_kid: issue({ ...header, kid: undefined }),
  wrong_key: issue(header, claims, b),
  duplicate_sub: issue(header, JSON.stringify(claims).replace("{", '{"s\\u0075b":"bob",')),
  duplicate_alg: issue(JSON.stringify(header).replace("{", '{"alg":"Ed25519",')),
  null_nbf: issue(header, { ...claims, nbf: null }),
  future_iat: issue(header, { ...claims, iat: 110 }),
  missing_exp: issue(header, { ...claims, exp: undefined }),
  extra_claim: issue(header, { ...claims, flag: false }),
  header_array: issue(Object.values(header)),
  payload_array: issue(header, Object.values(claims)),
  empty_sub: issue(header, { ...claims, sub: "" }),
  aud_array: issue(header, { ...claims, aud: ["support"] }),
};
console.log(JSON.stringify({ a: publicBytes(a), b: publicBytes(b), tokens }, null, 2));
