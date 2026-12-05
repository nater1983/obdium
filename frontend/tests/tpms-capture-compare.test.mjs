import assert from "node:assert/strict";
import { parseCapture, compareCaptures } from "../../tools/tpms-compare.mjs";

function test(assert) {
  function fixture(changed=false, includeIds=true) {
    const rows=[];
    const add=(label,rawPdu)=>rows.push(label+": "+JSON.stringify({rawPdu,verified:false},null,2));
    for(let i=0;i<4;i++){
      add("Sensor slot "+(i+1),[0x61,0x20+i,34,70,255,changed&&i===0?0xa1:0x81,0xc2]);
      add("Slot "+(i+1)+" diagnostics",[0x61,0x25+i,i===3?0x40:0,0]);
      if(includeIds) add("Unclassified identifier 0x"+(0x30+i).toString(16).toUpperCase(),[0x61,0x30+i,1,2,3,changed&&i===2?99:i]);
    }
    add("Module trouble codes",changed?[0x58,2,0x55,3,0x20,0x55,4,0xe0]:[0x58,1,0x55,4,0xe0]);
    return ["Identification: 5A 87 03 64 82 56 FF 36 0E 32 05 01 30 35 30 32 36 32 31 38 41 51","Complete reply",...rows,"Aggregate/individual pressure byte agreement: match, match, match, match","Live candidate pressure bytes received; captured module variant recognized. "+(includeIds?"13/13":"9/9")+" additional reads decoded. Normal OBD-II communication restored."].join("\n");
  }
  const a=parseCapture(fixture()),b=parseCapture(fixture(true));
  const c=compareCaptures(a,b);
  const noIds=parseCapture(fixture(false,false));
  assert.deepEqual(noIds.identifiers,[null,null,null,null]);
  assert.deepEqual(compareCaptures(a,noIds).identifiers.map(x=>x.changed),[null,null,null,null]);
  assert.deepEqual(compareCaptures(noIds,noIds).identifiers.map(x=>x.changed),[null,null,null,null]);
  assert.throws(()=>parseCapture(fixture(false,false).replace("9/9","13/13")));
  assert.throws(()=>parseCapture(fixture().replace("13/13","9/9")));
  const damaged=fixture(false,false).replace("restored.","restoredw");
  assert.throws(()=>parseCapture(damaged));
  const restored="> ATD\nOK\n\n[prompt received]\n\n> ATSH7DF\nOK\n\n[prompt received]\n\n> ATCRA\nOK\n\n[prompt received]\n\n> 0100\n7E8 06 41 00 BE 3E B8 13 \n7E9 06 41 00 98 18 00 01 \n\n[prompt received]\n\n> ATDPN\n6\n\n[prompt received]\n\n"+damaged;
  assert.equal(parseCapture(restored).warnings.length,1);
  assert.throws(()=>parseCapture(restored.replace("7E8 06 41 00","7E8 03 7F 01")));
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
