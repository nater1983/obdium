import assert from "node:assert/strict";
import { faultSlot, faultSnapshot, compareFaults } from "../scripts/tpms-faults.mjs";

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

tests(assert);
console.log('TPMS fault reporting tests passed');
