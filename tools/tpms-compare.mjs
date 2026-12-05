// Offline analysis only: does not open an adapter or transmit diagnostic messages.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export function parseCapture(text) {
  const fail=reason=>{throw new Error(reason)};
  const source=text.replace(/\r\n/g,"\n");
  const identification="Identification: 5A 87 03 64 82 56 FF 36 0E 32 05 01 30 35 30 32 36 32 31 38 41 51\nComplete reply";
  if(!source.includes(identification))fail("Expected complete 05026218AQ identification");
  if(!/^Aggregate\/individual pressure byte agreement: match, match, match, match$/m.test(source) ||
     !/^Live candidate pressure bytes received; captured module variant recognized\. 13\/13 additional reads decoded\. Normal OBD-II communication restored\.$/m.test(source))fail("Expected complete restored 13-read scan");
  const byteArray=p=>Array.isArray(p)&&p.every(n=>Number.isInteger(n)&&n>=0&&n<=255);
  const records=new Map();
  for(const match of source.matchAll(/^(Sensor slot [1-4]|Slot [1-4] diagnostics|Module trouble codes|Unclassified identifier 0x3[0-3]): (\{[\s\S]*?^\})$/gm)){
    if(records.has(match[1]))fail("Duplicate record "+match[1]);
    const obj=JSON.parse(match[2]);
    if(!byteArray(obj.rawPdu)||obj.verified!==false)fail("Invalid record "+match[1]);
    records.set(match[1],obj.rawPdu);
  }
  if(records.size!==13)fail("Expected all 13 diagnostic records");
  const slots=[];
  const identifiers=[];
  for(let i=0;i<4;i++){
    const p=records.get("Sensor slot "+(i+1)), d=records.get("Slot "+(i+1)+" diagnostics");
    const id=records.get("Unclassified identifier 0x"+(0x30+i).toString(16).toUpperCase());
    if(![6,7].includes(p.length)||p[0]!==0x61||p[1]!==0x20+i||
       d.length!==4||d[0]!==0x61||d[1]!==0x25+i||
       id.length!==6||id[0]!==0x61||id[1]!==0x30+i)fail("Unexpected diagnostic header or length");
    slots.push({sample:p.slice(2),diagnostic:d.slice(2)});
    identifiers.push(id.slice(2));
  }
  const dtc=records.get("Module trouble codes");
  if(dtc[0]!==0x58||dtc.length!==2+3*dtc[1])fail("Invalid DTC payload length");
  return {slots,identifiers,dtc};
}

export function compareCaptures(before,after) {
  const hex=n=>n.toString(16).toUpperCase().padStart(2,"0");
  const bytes=a=>a.map(hex).join(" ");
  const delta=(a,b)=>a.length===b.length?bytes(a.map((v,i)=>v^b[i])):"length changed";
  return {slots:before.slots.map((a,i)=>{
    const b=after.slots[i];
    return {slot:i+1, sampleBefore:bytes(a.sample),sampleAfter:bytes(b.sample),
      sampleXor:delta(a.sample,b.sample),diagnosticBefore:bytes(a.diagnostic),
      diagnosticAfter:bytes(b.diagnostic),diagnosticXor:delta(a.diagnostic,b.diagnostic)};
  }),identifiers:before.identifiers.map((a,i)=>({record:"0x"+hex(0x30+i),changed:bytes(a)!==bytes(after.identifiers[i])})),
  dtcBefore:bytes(before.dtc),dtcAfter:bytes(after.dtc)};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if(process.argv.length!==4) throw new Error("Usage: node tools/tpms-compare.mjs before.txt after.txt");
    const [before,after]=process.argv.slice(2).map(path=>parseCapture(readFileSync(path,"utf8")));
    const result=compareCaptures(before,after);
    console.table(result.slots);
    console.table(result.identifiers);
    console.log("DTC PDU before:",result.dtcBefore);
    console.log("DTC PDU after: ",result.dtcAfter);
    console.log("Raw byte comparison only; no sensor mode, ID semantics, freshness or fault cause inferred.");
  } catch(error) {
    console.error("Cannot compare captures:",error.message);
    process.exitCode=1;
  }
}
