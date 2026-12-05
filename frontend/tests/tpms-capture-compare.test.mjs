import assert from "node:assert/strict";
import { parseCapture, compareCaptures } from "../../tools/tpms-compare.mjs";

function test(assert) {
  function fixture(changed=false) {
    const rows=[];
    const add=(label,rawPdu)=>rows.push(label+": "+JSON.stringify({rawPdu,verified:false},null,2));
    for(let i=0;i<4;i++){
      add("Sensor slot "+(i+1),[0x61,0x20+i,34,70,255,changed&&i===0?0xa1:0x81,0xc2]);
      add("Slot "+(i+1)+" diagnostics",[0x61,0x25+i,i===3?0x40:0,0]);
      add("Unclassified identifier 0x"+(0x30+i).toString(16).toUpperCase(),[0x61,0x30+i,1,2,3,changed&&i===2?99:i]);
    }
    add("Module trouble codes",changed?[0x58,2,0x55,3,0x20,0x55,4,0xe0]:[0x58,1,0x55,4,0xe0]);
    return ["Identification: 5A 87 03 64 82 56 FF 36 0E 32 05 01 30 35 30 32 36 32 31 38 41 51","Complete reply",...rows,"Aggregate/individual pressure byte agreement: match, match, match, match","Live candidate pressure bytes received; captured module variant recognized. 13/13 additional reads decoded. Normal OBD-II communication restored."].join("\n");
  }
  const a=parseCapture(fixture()),b=parseCapture(fixture(true));
  const c=compareCaptures(a,b);
  assert.equal(c.slots[0].sampleXor,"00 00 00 20 00");
  assert.equal(c.slots[3].diagnosticXor,"00 00");
  assert.equal(c.slots[3].diagnosticAfter,"40 00");
  assert.deepEqual(c.identifiers.map(x=>x.changed),[false,false,true,false]);
  assert.equal(c.dtcAfter,"58 02 55 03 20 55 04 E0");
  assert.equal(parseCapture(fixture().replaceAll("\n","\r\n")).slots.length,4);
  assert.throws(()=>parseCapture(fixture().replace("13/13","12/13")));
  assert.throws(()=>parseCapture(fixture().replace("41 51","41 52")));
  assert.throws(()=>parseCapture(fixture().replace("match, match, match, match","match, match, different, match")));
  assert.throws(()=>parseCapture(fixture().replace("Sensor slot 1:","Sensor slot 2:")));
  assert.throws(()=>parseCapture(fixture().replace("Unclassified identifier 0x33:","Other:")));
  assert.throws(()=>parseCapture(fixture().replace('"verified": false','"verified": true')));
  assert.throws(()=>parseCapture(fixture().replace("Normal OBD-II communication restored.","Restoration failed.")));
}

test(assert);
console.log('TPMS offline capture comparison tests passed');
