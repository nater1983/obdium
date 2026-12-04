// Local-only research comparison; never promotes raw WCM records to verified IDs.
export function parseEnteredId(value, radix) {
  const text = value.trim();
  if (radix === "hex") {
    if (!/^(?:0x)?[0-9a-f]{1,8}$/i.test(text)) return null;
    return text.replace(/^0x/i, "").toUpperCase().padStart(8, "0");
  }
  if (radix !== "decimal" || !/^[0-9]{1,10}$/.test(text)) return null;
  const n = Number(text);
  return n <= 0xffffffff ? n.toString(16).toUpperCase().padStart(8, "0") : null;
}

export function compareIdentifiers(raw, values, radix) {
  const entered = values.map(value => parseEnteredId(value, radix));
  if (entered.length !== 4 || entered.some(value => value === null)) return { kind: "invalid" };
  if (new Set(entered).size !== 4) return { kind: "duplicate-entered" };
  if (raw.length !== 4 || raw.some(value => typeof value !== "string" || !/^[0-9A-F]{8}$/.test(value))) return { kind: "unavailable" };
  if (new Set(raw).size !== 4) return { kind: "duplicate-records" };
  const orders = [
    { order: "received", records: raw },
    { order: "reversed", records: raw.map(value => value.match(/../g).reverse().join("")) }
  ];
  const matches = orders.map(({ order, records }) => ({
    order, indices: entered.map(value => records.indexOf(value))
  }));
  const full = matches.filter(match => match.indices.every(index => index >= 0));
  if (full.length === 2) return { kind: "ambiguous" };
  if (full.length === 1) return { kind: "match", ...full[0] };
  return { kind: "no-match", counts: matches.map(match => match.indices.filter(index => index >= 0).length) };
}
