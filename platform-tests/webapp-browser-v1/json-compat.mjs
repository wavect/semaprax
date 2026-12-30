// node json-compat.mjs /absolute/generated/site
import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

assert.equal(process.argv.length, 3, "pass the generated site directory");
const url = pathToFileURL(resolve(process.argv[2], "runtime.js")).href;
const original = JSON.parse;
for (const masked of [false, true]) {
  try {
    if (masked) {
      JSON.parse = (text, reviver) => original(text, reviver && ((key, value) => reviver(key, value)));
    }
    const rt = await import(url + (masked ? "?without-context" : "?with-context"));
    const int = value => rt.decodeValue({ type: "int" }, {}, value);
    const float = value => rt.decodeValue({ type: "float" }, {}, value);
    for (const [wire, expected] of [
      ["9223372036854775807", 9223372036854775807n],
      ["-9223372036854775808", -9223372036854775808n],
      ["9007199254740993.0", 9007199254740993n], ["123.000", 123n], ["1.20e2", 120n], ["-7e0", -7n], ["0e999999", 0n],
    ]) {
      const parsed = rt.parseJSON(wire);
      assert.equal(rt.isJSONNumber(parsed), true, wire);
      assert.deepEqual(int(parsed), [expected], wire);
    }
    for (const wire of ["9223372036854775808", "-9223372036854775809", "1.1", "1.00000000000000001", "1e-9999", "1e-1", "1e1000"]) {
      assert.equal(int(rt.parseJSON(wire))[0], undefined, wire);
    }
    const nested = rt.parseJSON('{"a":[9223372036854775807,{"n":-9223372036854775808}],"quoted":"9223372036854775807","escaped":"\\\"123\\\"","sentinel":"__semaprax_number_0__"}');
    assert.equal(int(nested.a[0])[0], 9223372036854775807n);
    assert.equal(int(nested.a[1].n)[0], -9223372036854775808n);
    assert.equal(rt.isJSONNumber(nested.quoted), false);
    assert.equal(nested.escaped, '"123"');
    assert.equal(nested.sentinel, "__semaprax_number_0__");
    const keys = rt.parseJSON(String.raw`{"n1" : "n42", "s":"", "\u0032": "s1", "x\"3":9007199254740993}`);
    assert.equal(keys.n1, "n42");
    assert.equal(keys.s, "");
    assert.equal(keys["2"], "s1");
    assert.deepEqual(rt.decodeValue({ type: "ref" }, {}, keys['x"3']), [9007199254740993n]);
    assert.equal(int(nested.quoted)[0], 9223372036854775807n);
    assert.equal(rt.isJSONNumber(rt.parseJSON('{"n":1,"n":"2"}').n), false);
    assert.equal(int(rt.parseJSON('{"n":"2","n":3}').n)[0], 3n);
    assert.deepEqual(float(rt.parseJSON("1.25e2")), [125]);
    assert.equal(float(rt.parseJSON("1e1000"))[0], undefined);
    for (const wire of ["", "01", "1.", '{1:"x"}', "[1,]", '{"a":1,}', '"unterminated', "true false"]) {
      assert.throws(() => rt.parseJSON(wire), SyntaxError, wire);
    }
  } finally {
    JSON.parse = original;
  }
}
console.log("JSON numeric compatibility passed with and without source context");
