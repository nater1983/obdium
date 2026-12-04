import assert from "node:assert/strict";
import { decodeIdentifierRecords, summarizeIdentifiers, identifierSnapshot, compareIdentifierSnapshots } from "../scripts/tpms-identifiers.mjs";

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

function testComparison(assert) {
  const values=["A1234567","00000001","FFFFFFFF","01020304"];
  const records=values.map((hex,i)=>({lid:0x30+i,hex}));
  const baseline=identifierSnapshot(records);
  assert.deepEqual(baseline,values);
  assert.deepEqual(compareIdentifierSnapshots(baseline,baseline),[false,false,false,false]);
  assert.deepEqual(compareIdentifierSnapshots(baseline,["A1234567","00000002","FFFFFFFF","01020304"]),[false,true,false,false]);
  assert.deepEqual(compareIdentifierSnapshots(baseline,[values[1],values[0],values[2],values[3]]),[true,true,false,false]);
  assert.equal(identifierSnapshot(records.slice(0,3)),null);
  assert.equal(identifierSnapshot([records[1],records[0],records[2],records[3]]),null);
  assert.equal(identifierSnapshot([...records.slice(0,3),{lid:0x33,hex:null}]),null);
  assert.equal(compareIdentifierSnapshots(null,baseline),null);
  assert.equal(compareIdentifierSnapshots(baseline,["A1234567","00000001","FFFFFFFF"]),null);
  assert.equal(compareIdentifierSnapshots(baseline,["A1234567","00000001","FFFFFFFF",null]),null);
  records[0].hex="00000000";
  assert.equal(baseline[0],"A1234567");
  assert.equal(compareIdentifierSnapshots(baseline,Array(4)),null);
}

testCases(assert);
testComparison(assert);
console.log('TPMS identifier reporting tests passed');
