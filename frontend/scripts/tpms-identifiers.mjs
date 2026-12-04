// Report WCM data without assuming sensor-ID semantics, wheel mapping or byte order.
export function decodeIdentifierRecords(reads) {
  const records = [];
  for (let lid = 0x30; lid <= 0x33; lid++) {
    const label = "Unclassified identifier 0x" + lid.toString(16).toUpperCase();
    const read = reads.find(r => r.operation === label);
    const obs = read?.observation;
    const data = obs?.result?.data;
    const pdu = obs?.rawPdu;
    const valid = !read?.error && obs?.result?.kind === "raw" &&
      Array.isArray(data) && data.length === 4 &&
      data.every(n => Number.isInteger(n) && n >= 0 && n <= 255) &&
      Array.isArray(pdu) && pdu.length === 6 && pdu[0] === 0x61 && pdu[1] === lid &&
      data.every((n,i) => pdu[i+2] === n);
    const hex = valid ? data.map(n => n.toString(16).toUpperCase().padStart(2,"0")).join("") : null;
    records.push({lid, hex, decimal: hex === null ? null : Number.parseInt(hex,16),
      error: hex === null ? (read?.error || "Not read or unavailable") : null});
  }
  return records;
}

export function summarizeIdentifiers(records) {
  const values = records.filter(r => r.hex !== null).map(r => r.hex);
  const distinct = new Set(values).size;
  return {received:values.length, distinct, repeated:distinct < values.length};
}
