export function faultSlot(part,code) {
  if(part !== "05026218AQ" || !/^C150[1-4]$/.test(code)) return null;
  return Number(code[4]);
}

export function faultSnapshot(read) {
  const obs=read?.observation;
  const data=obs?.result?.data;
  if(read?.error || obs?.result?.kind!=="faults" || !Array.isArray(data)) return null;
  if(!data.every(f=>f && /^[PCBU][0-3][0-9A-F]{3}$/.test(f.code) && Number.isInteger(f.rawStatus) && f.rawStatus>=0 && f.rawStatus<=255)) return null;
  if(new Set(data.map(f=>f.code)).size!==data.length) return null;
  return data.map(f=>({code:f.code,rawStatus:f.rawStatus}));
}

export function compareFaults(previous,current) {
  if(!Array.isArray(previous)||!Array.isArray(current)) return null;
  const old=new Map(previous.map(f=>[f.code,f.rawStatus]));
  const now=new Map(current.map(f=>[f.code,f.rawStatus]));
  return {added:current.filter(f=>!old.has(f.code)).map(f=>f.code),
    absent:previous.filter(f=>!now.has(f.code)).map(f=>f.code),
    statusChanged:current.filter(f=>old.has(f.code)&&old.get(f.code)!==f.rawStatus).map(f=>f.code)};
}

// DaimlerChrysler KWP2000 v2.2 (2002), section 4.3.6, table 4.3.6-1.
// Reference interpretation for matched calibration only; not UDS or sensor status.
export function decodeReferenceDtcStatus(part,status) {
  if(part!=="05026218AQ" || !Number.isInteger(status) || status<0 || status>255 || (status&0x0f)!==0) return null;
  return {state:["not detected","stored (not present)","pending","active and stored"][(status>>5)&3],
    testComplete:(status&0x10)===0, warningRequested:(status&0x80)!==0};
}

export function describeReferenceDtcStatus(part,status) {
  const decoded=decodeReferenceDtcStatus(part,status);
  return decoded===null ? "DTC state not decoded" :
    "Chrysler reference: "+decoded.state+"; test "+(decoded.testComplete?"complete":"not complete")+
    "; warning indicator "+(decoded.warningRequested?"requested":"not requested");
}
