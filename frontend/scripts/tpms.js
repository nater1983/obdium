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
function clearResults() {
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
    const item = document.createElement("li");
    item.textContent = label + ": " + (value === null ? (read?.error ?? "Not read or unavailable") : "0x" + value + " (unverified)");
    identifierList.append(item);
  }
}
function update() {
  run.disabled = busy || !connection || connection === "DEMO MODE" || !supported || !confirm.checked;
  confirm.disabled = busy;
  research.disabled = run.disabled;
  copy.disabled = busy || !output.value;
}
function clearVehicle() {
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
  const researchIdentifiers = research.checked && !research.disabled;
  research.checked = false;
  busy = true;
  clearResults();
  output.value = "";
  status.textContent = "Reading TPMS and restoring ordinary OBD-II communication…";
  update();
  try {
    const trace = await invoke("tpms_scan_live", { confirmed: confirm.checked, researchIdentifiers });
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
          "normal OBD-II communication restored. Sensor identities and physical measurements remain unverified.";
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
