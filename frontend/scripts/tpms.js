import { compareIdentifiers } from "./tpms-id-compare.mjs";
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const byId = id => document.getElementById(id);
const run = byId("tpms-probe-run");
const confirm = byId("tpms-probe-confirm");
const research = byId("tpms-research-identifiers");
const copy = byId("tpms-probe-copy");
const output = byId("tpms-probe-output");
const status = byId("tpms-probe-status");
const slots = byId("tpms-slots");
const moduleInfo = byId("tpms-module");
const faults = byId("tpms-faults");
const readSummary = byId("tpms-read-summary");
const identifierResults = byId("tpms-identifier-results");
const identifierList = byId("tpms-identifier-list");
const idCompare = byId("tpms-id-compare");
const idRadix = byId("tpms-id-radix");
const idInputs = ["fl", "fr", "rl", "rr"].map(wheel => byId("tpms-id-" + wheel));
const idResult = byId("tpms-id-result");
const idButton = byId("tpms-id-compare-run");
let candidateIds = [];
function resetIdComparison() {
  candidateIds = [];
  idCompare.hidden = true;
  idCompare.open = false;
  idRadix.value = "hex";
  idInputs.forEach(input => { input.value = ""; });
  idResult.textContent = "";
}
idButton.addEventListener("click", () => {
  const result = compareIdentifiers(candidateIds, idInputs.map(input => input.value), idRadix.value);
  const messages = {
    invalid: "Enter four valid unsigned 32-bit IDs in the selected format.",
    "duplicate-entered": "Duplicate entered IDs. Check the RF tool readings and transcription. This alone does not establish a vehicle fault.",
    unavailable: "Four complete raw records are required.",
    "duplicate-records": "Duplicate raw WCM records; their meaning remains unverified.",
    ambiguous: "Both byte orders match. Byte order remains ambiguous.",
    "no-match": result.counts ? "No complete correspondence. Received order: " + result.counts[0] + "/4; reversed order: " + result.counts[1] + "/4." : ""
  };
  if (result.kind !== "match") {
    idResult.textContent = messages[result.kind];
    return;
  }
  const wheels = ["Front left", "Front right", "Rear left", "Rear right"];
  idResult.textContent = "4/4 candidate correspondence in " + result.order + " byte order: " +
    result.indices.map((index, i) => wheels[i] + " → 0x" + (0x30 + index).toString(16).toUpperCase()).join("; ") +
    ". Manual comparison only; no diagnostic slot or ID semantics verified.";
});
for (const control of [...idInputs, idRadix]) {
  control.addEventListener("input", () => { idResult.textContent = ""; });
}

function clearResults() {
  resetIdComparison();
  slots.replaceChildren();
  moduleInfo.textContent = "";
  readSummary.textContent = "";
  identifierResults.hidden = true;
  identifierResults.open = false;
  identifierList.replaceChildren();
  faults.textContent = "Module trouble codes: not read.";
}
let connection = null;
let supported = false;
let busy = false;
let generation = 0;
// In-memory baseline for the immediately preceding complete scan only.
// Identical records do not establish sensor age or health.
let previousSensorRecords = null;
function sensorRecords(trace) {
  if (trace.reconnectRequired || trace.modulePartNumber !== "05026218AQ" ||
      !Array.isArray(trace.candidatePressuresPsi) || trace.candidatePressuresPsi.length !== 4 ||
      !trace.pressureAgreement?.every(v => v === true) || trace.pressureAgreement.length !== 4) return null;
  const reads = trace.additionalReads ?? [];
  const records = [];
  for (let i = 0; i < 4; i++) {
    const sample = reads.find(r => r.operation === "Sensor slot " + (i + 1));
    const diag = reads.find(r => r.operation === "Slot " + (i + 1) + " diagnostics");
    const pdu = sample?.observation?.rawPdu;
    if (sample?.error || diag?.error || !diag?.observation || !Array.isArray(pdu) ||
        ![6, 7].includes(pdu.length) || pdu[0] !== 0x61 || pdu[1] !== 0x20 + i ||
        !pdu.every(n => Number.isInteger(n) && n >= 0 && n <= 255)) return null;
    records.push(pdu.slice());
  }
  const fault = reads.find(r => r.operation === "Module trouble codes");
  return fault?.observation && !fault.error ? records : null;
}
function formatIdentifier(data) {
  if (!Array.isArray(data) || data.length !== 4 || !data.every(n => Number.isInteger(n) && n >= 0 && n <= 255)) return null;
  return data.map(n => n.toString(16).toUpperCase().padStart(2, "0")).join("");
}
function showIdentifierResults(reads) {
  identifierResults.hidden = false;
  for (let id = 0x30; id <= 0x33; id++) {
    const label = "Unclassified identifier 0x" + id.toString(16).toUpperCase();
    const read = reads.find(r => r.operation === label);
    const result = read?.observation?.result;
    const value = result?.kind === "raw" ? formatIdentifier(result.data) : null;
    candidateIds.push(value);
    const item = document.createElement("li");
    item.textContent = label + ": " + (value === null ? (read?.error ?? "Not read or unavailable") : "0x" + value + " (unverified)");
    identifierList.append(item);
  }
  idCompare.hidden = !candidateIds.every(value => value !== null);
}
function update() {
  run.disabled = busy || !connection || connection === "DEMO MODE" || !supported || !confirm.checked;
  confirm.disabled = busy;
  research.disabled = run.disabled;
  copy.disabled = busy || !output.value;
}
function clearVehicle() {
  previousSensorRecords = null;
  supported = false;
  confirm.checked = false;
  research.checked = false;
  clearResults();
  byId("tpms-vehicle").textContent = "Waiting for vehicle identification";
}
listen("connection-status", ({ payload }) => {
  const next = payload.connected ? payload.serialPort || null : null;
  if (next !== connection) {
    ++generation;
    clearVehicle();
    if (!busy) status.textContent = next ? "Waiting for vehicle identification." : "Connect normally to begin.";
  }
  connection = next;
  byId("tpms-connection").textContent = next ? "Adapter: " + next : "Not connected";
  update();
});
listen("vehicle-details", ({ payload }) => {
  if (!connection || connection === "DEMO MODE") return;
  const make = String(payload.make || "").trim().toLowerCase();
  const model = String(payload.model || "").trim().toLowerCase();
  supported = make === "jeep" && model === "compass" && Number(payload.year) === 2014;
  if (!supported) previousSensorRecords = null;
  byId("tpms-vehicle").textContent = [payload.year,payload.make,payload.model].filter(Boolean).join(" ");
  if (!busy) status.textContent = supported ? "Ready for read-only TPMS scan." : "No supported live TPMS route for this vehicle.";
  update();
});
confirm.addEventListener("change", update);
copy.addEventListener("click", async () => {
  try { await navigator.clipboard.writeText(output.value); }
  catch (_) { output.closest("details").open = true; output.focus(); output.select(); }
});
run.addEventListener("click", async () => {
  if (run.disabled) return;
  const started = generation;
  const baseline = previousSensorRecords;
  previousSensorRecords = null;
  const researchIdentifiers = research.checked && !research.disabled;
  busy = true;
  clearResults();
  output.value = "";
  status.textContent = "Reading TPMS and restoring ordinary OBD-II communication…";
  update();
  try {
    const trace = await invoke("tpms_scan_live", { confirmed: confirm.checked, researchIdentifiers });
    const currentRecords = started === generation && supported ? sensorRecords(trace) : null;
    const recordChanges = baseline && currentRecords ? currentRecords.map((record, i) =>
      record.length !== baseline[i].length || record.some((byte, k) => byte !== baseline[i][k])) : null;
    previousSensorRecords = currentRecords;
    const lines = ["Live TPMS candidate scan", "Protocol: " + (trace.protocol ?? "unknown"), ""];
    for (const entry of trace.entries) {
      lines.push("> " + entry.command, entry.response.replaceAll("\r", "\n") || "(empty)",
        entry.complete ? "[prompt received]" : "[incomplete: " + entry.error + "]", "");
    }
    if (trace.identification) lines.push("Identification: " + trace.identification.capturedPduHex,
      trace.identification.complete ? "Complete reply" : "Incomplete reply");
    if (trace.decodeError) lines.push("Decoder: " + trace.decodeError);
    if (trace.observation) lines.push(JSON.stringify(trace.observation, null, 2));
    for (const read of trace.additionalReads ?? []) {
      lines.push(read.operation + ": " + (read.error ?? JSON.stringify(read.observation, null, 2)));
    }
    if (trace.pressureAgreement?.some(v => v != null)) {
      lines.push("Aggregate/individual pressure byte agreement: " + trace.pressureAgreement.map(v => v == null ? "unavailable" : v ? "match" : "different").join(", "));
    }
    if (recordChanges) lines.push("Individual record comparison with previous complete scan: " +
      recordChanges.map(changed => changed ? "changed" : "unchanged").join(", ") +
      " (not a freshness or health test)");
    lines.push(trace.outcome);
    output.value = lines.join("\n");
    status.textContent = trace.outcome;
    // Retain historical transcript after a disconnect, but never attach
    // measurements to a changed vehicle connection.
    const reads = trace.additionalReads ?? [];
    if (started === generation && !trace.reconnectRequired) {
      if (trace.modulePartNumber) {
        moduleInfo.textContent = "Module part number: " + trace.modulePartNumber + " (read route vehicle-tested on 2014 Compass; measurements remain candidates).";
        const normal = reads.filter(r => !r.operation.startsWith("Unclassified identifier "));
        const identifiers = reads.filter(r => r.operation.startsWith("Unclassified identifier "));
        readSummary.textContent = "Diagnostic records decoded: " + normal.filter(r => r.observation != null).length + "/9; " +
          (researchIdentifiers ? "unclassified records decoded: " + identifiers.filter(r => r.observation != null).length + "/4; " : "") +
          "normal OBD-II communication restored. Sensor identities and physical measurements remain unverified." +
          (recordChanges ? " Unchanged records do not prove stale measurements or sensor faults." : "");
        if (researchIdentifiers) showIdentifierResults(reads);
      }
    }
    if (started === generation && !trace.reconnectRequired && trace.candidatePressuresPsi) {
      const faultRead = reads.find(r => r.operation === "Module trouble codes");
      if (faultRead?.observation?.result?.kind === "faults") {
        const codes = faultRead.observation.result.data;
        faults.textContent = codes.length ? "Candidate module trouble codes: " + codes.map(f =>
          f.code + (trace.modulePartNumber === "05026218AQ" && f.code === "C1504" ? " — Tire pressure sensor 4 internal fault" : "") + " (status 0x" + f.rawStatus.toString(16).toUpperCase().padStart(2,"0") + ")").join(" · ") :
          "Module returned zero fault records (reference decoding).";
      } else if (faultRead) faults.textContent = "Module trouble codes: unavailable (" + faultRead.error + ")";
      trace.candidatePressuresPsi.forEach((psi, i) => {
        const tile = document.createElement("div");
        tile.className = "tpms-slot";
        const title = document.createElement("h3");
        title.textContent = "Sensor slot " + (i + 1);
        const value = document.createElement("p");
        value.className = "tpms-value";
        value.textContent = psi + " candidate PSI · " + (psi * 6.894757293168).toFixed(1) + " kPa";
        tile.append(title, value);
        const sample = reads.find(r => r.operation === "Sensor slot " + (i + 1))?.observation?.result?.data?.[0];
        const diagnostic = reads.find(r => r.operation === "Slot " + (i + 1) + " diagnostics")?.observation?.result?.data?.[0];
        const agreement = trace.pressureAgreement?.[i];
        if (agreement != null) {
          const comparison = document.createElement("p");
          comparison.textContent = agreement ? "Individual pressure byte matches aggregate." : "Individual pressure byte differs from aggregate; values may have updated between reads.";
          tile.append(comparison);
        }
        if (recordChanges) {
          const change = document.createElement("p");
          change.textContent = "Individual record: " + (recordChanges[i] ? "changed" : "unchanged") + " since previous complete scan.";
          tile.append(change);
        }
        const extra = document.createElement("p");
        extra.textContent = "Temperature (candidate): " + (sample?.candidateTemperatureC == null ? "Unavailable" : sample.candidateTemperatureC + " °C");
        tile.append(extra);
        if (sample?.rawStatus != null || diagnostic?.rawWarningBits != null) {
          const raw = document.createElement("p");
          const hex = n => n == null ? "unavailable" : "0x" + n.toString(16).toUpperCase().padStart(2,"0");
          raw.textContent = "Raw status: " + hex(sample?.rawStatus) + " · Fault: " + hex(diagnostic?.rawFaultBits) + " · Warning: " + hex(diagnostic?.rawWarningBits);
          tile.append(raw);
        }
        slots.append(tile);
      });
    }
  } catch (error) {
    status.textContent = "Scan failed: " + String(error);
  } finally {
    busy = false;
    update();
  }
});
