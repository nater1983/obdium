import assert from "node:assert/strict";
import { decodeIdentifierRecords, summarizeIdentifiers } from "../scripts/tpms-identifiers.mjs";

function testCases(assert) {
  const read = (lid, data) => ({operation:"Unclassified identifier 0x"+lid.toString(16).toUpperCase(),observation:{rawPdu:[0x61,lid,...data],result:{kind:"raw",data},verified:false}});
  const source = [read(0x30,[0xa1,0x23,0x45,0x67]),read(0x31,[0x00,0x00,0x00,0x01]),read(0x32,[0xff,0xff,0xff,0xff]),read(0x33,[0x01,0x02,0x03,0x04])];
  let records=decodeIdentifierRecords(source);
  assert.equal(records[0].hex,"A1234567");
  assert.equal(records[0].decimal,2703443303);
  assert.equal(records[1].hex,"00000001");
  assert.equal(records[1].decimal,1);
  assert.equal(records[2].decimal,4294967295);
  assert.equal(records[3].decimal,16909060);
  assert.deepEqual(summarizeIdentifiers(records),{received:4,distinct:4,repeated:false});
  records=decodeIdentifierRecords([source[0],read(0x31,[0xa1,0x23,0x45,0x67]),source[2],source[3]]);
  assert.deepEqual(summarizeIdentifiers(records),{received:4,distinct:3,repeated:true});
  const malformed=read(0x31,[1,2,3,4]);malformed.observation.rawPdu[1]=0x30;
  records=decodeIdentifierRecords([source[0],malformed,{operation:"Unclassified identifier 0x32",error:"NO DATA"},read(0x33,[0,0,256,1])]);
  assert.deepEqual(summarizeIdentifiers(records),{received:1,distinct:1,repeated:false});
  assert.equal(records[1].hex,null);
  assert.equal(records[2].error,"NO DATA");
  assert.equal(records[3].decimal,null);
  assert.equal(decodeIdentifierRecords([read(0x30,[0,0,0,0])])[0].decimal,0);
  assert.deepEqual(summarizeIdentifiers(decodeIdentifierRecords([])),{received:0,distinct:0,repeated:false});
}

testCases(assert);
console.log('TPMS identifier reporting tests passed');
