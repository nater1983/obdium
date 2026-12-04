import assert from "node:assert/strict";
import { parseEnteredId, compareIdentifiers } from "../scripts/tpms-id-compare.mjs";

function testCases(assert) {
  const raw = ["A1234567", "B2345678", "F3456789", "01020304"];
  assert.equal(parseEnteredId("0x01020304", "hex"), "01020304");
  assert.equal(parseEnteredId("16909060", "decimal"), "01020304");
  assert.equal(parseEnteredId("4294967295", "decimal"), "FFFFFFFF");
  for (const bad of ["", "-1", "4294967296", "1.5", "1e3", "0x12"]) assert.equal(parseEnteredId(bad, "decimal"), null);
  for (const bad of ["", "123456789", "AB CD", "0x", "-1"]) assert.equal(parseEnteredId(bad, "hex"), null);
  assert.deepEqual(compareIdentifiers(raw, [raw[2],raw[0],raw[3],raw[1]], "hex"), {kind:"match", order:"received", indices:[2,0,3,1]});
  assert.deepEqual(compareIdentifiers(raw, ["674523A1","785634B2","896745F3","04030201"], "hex"), {kind:"match", order:"reversed", indices:[0,1,2,3]});
  assert.deepEqual(compareIdentifiers(raw, raw.map(v => String(parseInt(v,16))), "decimal"), {kind:"match", order:"received", indices:[0,1,2,3]});
  assert.equal(compareIdentifiers(raw, [raw[0],raw[0],raw[2],raw[3]], "hex").kind, "duplicate-entered");
  assert.equal(compareIdentifiers([raw[0],raw[0],raw[2],raw[3]], raw, "hex").kind, "duplicate-records");
  assert.equal(compareIdentifiers([raw[0],null,raw[2],raw[3]], raw, "hex").kind, "unavailable");
  assert.equal(compareIdentifiers(raw, ["","B2345678","F3456789","01020304"], "hex").kind, "invalid");
  const symmetrical = ["01020201","03040403","05060605","07080807"];
  assert.equal(compareIdentifiers(symmetrical, symmetrical, "hex").kind, "ambiguous");
  assert.deepEqual(compareIdentifiers(raw, ["A1234567","B2345678","F3456789","FFFFFFFF"], "hex"), {kind:"no-match",counts:[3,0]});
}

testCases(assert);
console.log('TPMS identifier comparison tests passed');
