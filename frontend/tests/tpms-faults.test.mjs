import assert from "node:assert/strict";
import { faultSlot, faultSnapshot, compareFaults, decodeReferenceDtcStatus, describeReferenceDtcStatus } from "../scripts/tpms-faults.mjs";

function tests(assert) {
  const part="05026218AQ";
  for(let i=1;i<=4;i++)assert.equal(faultSlot(part,"C150"+i),i);
  assert.equal(faultSlot("other","C1504"),null);
  assert.equal(faultSlot(part,"C1505"),null);
  const read=data=>({observation:{result:{kind:"faults",data}}});
  const a=faultSnapshot(read([{code:"C1504",rawStatus:224}]));
  const b=faultSnapshot(read([{code:"C1503",rawStatus:32},{code:"C1504",rawStatus:224}]));
  assert.deepEqual(compareFaults(a,b),{added:["C1503"],absent:[],statusChanged:[]});
  assert.deepEqual(compareFaults(b,a),{added:[],absent:["C1503"],statusChanged:[]});
  assert.deepEqual(compareFaults(b,[{code:"C1503",rawStatus:224},{code:"C1504",rawStatus:224}]),{added:[],absent:[],statusChanged:["C1503"]});
  assert.deepEqual(compareFaults(b,faultSnapshot(read([]))),{added:[],absent:["C1503","C1504"],statusChanged:[]});
  assert.equal(faultSnapshot(undefined),null);
  assert.equal(faultSnapshot(read([{code:"C1504",rawStatus:256}])),null);
  assert.equal(faultSnapshot(read([{code:"C1504",rawStatus:0},{code:"C1504",rawStatus:1}])),null);
  assert.equal(compareFaults(a,null),null);
}

function statusTests(assert) {
  const part="05026218AQ";
  assert.deepEqual(decodeReferenceDtcStatus(part,0x20),{state:"stored (not present)",testComplete:true,warningRequested:false});
  assert.deepEqual(decodeReferenceDtcStatus(part,0xe0),{state:"active and stored",testComplete:true,warningRequested:true});
  assert.equal(decodeReferenceDtcStatus(part,0x40).state,"pending");
  assert.equal(decodeReferenceDtcStatus(part,0).state,"not detected");
  assert.equal(decodeReferenceDtcStatus(part,0x10).testComplete,false);
  assert.equal(decodeReferenceDtcStatus(part,0xa0).warningRequested,true);
  for(const value of [0x21,0xe1,-1,256,null,1.5,undefined,"224"]) assert.equal(decodeReferenceDtcStatus(part,value),null);
  assert.equal(decodeReferenceDtcStatus("05026218AR",0xe0),null);
  assert.equal(decodeReferenceDtcStatus(null,0xe0),null);
  assert.equal(describeReferenceDtcStatus(part,0xe0),"Chrysler reference: active and stored; test complete; warning indicator requested");
  assert.equal(describeReferenceDtcStatus(part,0x23),"DTC state not decoded");
}

tests(assert);
statusTests(assert);
console.log('TPMS fault reporting tests passed');
