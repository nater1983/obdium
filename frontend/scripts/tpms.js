import { faultSlot, faultSnapshot, compareFaults, describeReferenceDtcStatus } from "./tpms-faults.mjs";
import { decodeIdentifierRecords, summarizeIdentifiers, identifierSnapshot, compareIdentifierSnapshots } from "./tpms-identifiers.mjs";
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
const identifierSummary = byId("tpms-identifier-summary");
function clearResults() {
  slots.replaceChildren();
  moduleInfo.textContent = "TPMS module: not yet discovered.";
  readSummary.textContent = "";
  identifierResults.hidden = true;
  identifierResults.open = false;
  identifierList.replaceChildren();
  identifierSummary.textContent = "";
  faults.textContent = "Module fault codes: not read.";
}
let connection = null;
let supported = false;
let busy = false;
let generation = 0;
// In-memory baseline for the immediately preceding complete scan only.
// Identical records do not establish sensor age or health.
let previousSensorRecords = null;
let previousIdentifierRecords = null;
let previousFaultRecords = null;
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
function showIdentifierResults(reads, changes) {
  identifierResults.hidden = false;
  const records = decodeIdentifierRecords(reads);
  const summary = summarizeIdentifiers(records);
  for (const record of records) {
    const item = document.createElement("li");
    const label = "0x" + record.lid.toString(16).toUpperCase();
    item.textContent = label + ": " + (record.hex === null ? record.error :
      "0x" + record.hex + " · " + record.decimal + " unsigned decimal (unverified)" +
      (changes ? (changes[record.lid - 0x30] ? " · changed" : " · unchanged") : ""));
    identifierList.append(item);
  }
  identifierSummary.textContent = summary.received + "/4 records available; " +
    summary.distinct + " distinct returned values." +
    (summary.repeated ? " Repeated raw values detected; this does not establish duplicate installed sensor IDs." : "") +
    (changes ? " Compared with the previous complete scan on this connection; changes do not establish registration." : "");
}
function update() {
  run.disabled = busy || !connection || connection === "DEMO MODE" || !supported || !confirm.checked;
  confirm.disabled = busy;
  research.disabled = run.disabled;
  copy.disabled = busy || !output.value;
}
function clearVehicle() {
  previousFaultRecords = null;
  previousSensorRecords = null;
  previousIdentifierRecords = null;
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
  // Eligibility comes from the backend's existing VIN-decoded vehicle
  // identity and OBD TPMS profile cache, not a second frontend vehicle table.
  supported = payload.tpmsSupported === true;
  if (!supported) {
    previousFaultRecords = null;
    previousSensorRecords = null;
    previousIdentifierRecords = null;
  }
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
  const identifierBaseline = previousIdentifierRecords;
  const faultBaseline = previousFaultRecords;
  previousFaultRecords = null;
  previousSensorRecords = null;
  previousIdentifierRecords = null;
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
    const currentIdentifiers = researchIdentifiers && currentRecords ?
      identifierSnapshot(decodeIdentifierRecords(trace.additionalReads ?? [])) : null;
    const identifierChanges = compareIdentifierSnapshots(identifierBaseline, currentIdentifiers);
    previousIdentifierRecords = currentIdentifiers;
    const faultRead = (trace.additionalReads ?? []).find(r => r.operation === "Module trouble codes");
    const currentFaults = started === generation && supported && !trace.reconnectRequired &&
      trace.modulePartNumber === "05026218AQ" ? faultSnapshot(faultRead) : null;
    const faultChanges = compareFaults(faultBaseline, currentFaults);
    previousFaultRecords = currentFaults;
    const faultComparison = faultChanges ? [
      faultChanges.added.length ? "Newly reported: " + faultChanges.added.join(", ") : "",
      faultChanges.absent.length ? "No longer reported: " + faultChanges.absent.join(", ") : "",
      faultChanges.statusChanged.length ? "Raw status changed: " + faultChanges.statusChanged.join(", ") : ""
    ].filter(Boolean).join("; ") || "No changes in returned codes or raw statuses." : "";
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
    if (identifierChanges) lines.push("Raw identifier comparison with previous complete scan: " +
      identifierChanges.map((changed,i) => "0x" + (0x30+i).toString(16).toUpperCase() + " " + (changed ? "changed" : "unchanged")).join(", ") +
      " (not proof of sensor registration)");
    if (faultComparison) lines.push("DTC comparison with previous valid read: " + faultComparison + " (not active/history interpretation)");
    lines.push(trace.outcome);
    output.value = lines.join("\n");
    status.textContent = trace.outcome;
    // Retain historical transcript after a disconnect, but never attach
    // measurements to a changed vehicle connection.
    const reads = trace.additionalReads ?? [];
    if (started === generation && !trace.reconnectRequired) {
      if (trace.moduleVerified && trace.modulePartNumber) {
        moduleInfo.textContent = (trace.moduleName || "TPMS module") +
          " · Part number: " + trace.modulePartNumber +
          " · Profile: " + (trace.profileKey || "catalog match") +
          " · Exact captured module variant recognized; read values remain candidates.";
      } else if (trace.identifiedPartNumber) {
        moduleInfo.textContent = "Unrecognized TPMS module part number: " + trace.identifiedPartNumber +
          ". No module profile was selected; manufacturer-specific reads were not run.";
      } else if (trace.identification?.complete) {
        moduleInfo.textContent = "Module identification response received, but no supported part number was decoded.";
      }
      if (trace.moduleVerified) {
        const normal = reads.filter(r => !r.operation.startsWith("Unclassified identifier "));
        const identifiers = reads.filter(r => r.operation.startsWith("Unclassified identifier "));
        readSummary.textContent = "Diagnostic records decoded: " + normal.filter(r => r.observation != null).length + "/10; " +
          (researchIdentifiers ? "unclassified records decoded: " + identifiers.filter(r => r.observation != null).length + "/4; " : "") +
          "normal OBD-II communication restored. Sensor identities and physical measurements remain unverified." +
          (recordChanges ? " Unchanged records do not prove stale measurements or sensor faults." : "");
        if (researchIdentifiers) showIdentifierResults(reads, identifierChanges);
      }
    }
    if (started === generation && !trace.reconnectRequired && trace.candidatePressuresPsi) {
      const codes = currentFaults;
      const hexStatus = n => "0x" + n.toString(16).toUpperCase().padStart(2,"0");
      if (codes !== null) {
        faults.textContent = (codes.length ? "Candidate module trouble codes: " + codes.map(f => {
          const slot = faultSlot(trace.modulePartNumber, f.code);
          return f.code + (slot === null ? "" : " — Tire pressure sensor " + slot + " internal fault") +
            " (raw status " + hexStatus(f.rawStatus) + "; " + describeReferenceDtcStatus(trace.modulePartNumber, f.rawStatus) + ")";
        }).join(" · ") : "Module returned zero fault records (reference decoding).") +
          (faultComparison ? " Previous valid read: " + faultComparison : "") +
          (codes.length ? " Status interpretation follows the Chrysler KWP2000 reference; exact module applicability remains unverified." : "");
      } else if (faultRead) faults.textContent = "Module fault codes: unavailable (" + (faultRead.error ?? "unvalidated response") + ")";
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
        const reported = codes?.filter(f => faultSlot(trace.modulePartNumber, f.code) === i + 1) ?? [];
        if (reported.length) {
          const faultNote = document.createElement("p");
          faultNote.textContent = "Module-reported sensor fault: " + reported.map(f =>
            f.code + " (raw status " + hexStatus(f.rawStatus) + "; " +
            describeReferenceDtcStatus(trace.modulePartNumber, f.rawStatus) + ")").join(", ") +
            ". Reference interpretation; exact module applicability and wheel location unverified.";
          tile.append(faultNote);
        }
        slots.append(tile);
      });

      // The WCM returned a fifth sensor-record slot in the live capture.
      // Its wheel assignment and zero-valued fields are not established, so
      // expose the raw candidate without presenting it as a tire reading.
      const extraRead = reads.find(r => r.operation === "Sensor slot 5");
      if (extraRead?.observation) {
        const extraSample = extraRead.observation.result?.data?.[0];
        const extraTile = document.createElement("div");
        extraTile.className = "tpms-slot";
        const extraTitle = document.createElement("h3");
        extraTitle.textContent = "Additional module slot 5";
        const extraNote = document.createElement("p");
        extraNote.textContent = "Returned by the module; wheel position and sensor presence are unknown.";
        const raw = document.createElement("p");
        const bytes = extraRead.observation.rawPdu;
        raw.textContent = "Raw response: " + (Array.isArray(bytes) ?
          bytes.map(n => Number(n).toString(16).toUpperCase().padStart(2, "0")).join(" ") : "unavailable");
        const fields = document.createElement("p");
        const hex = n => n == null ? "unavailable" : "0x" + n.toString(16).toUpperCase().padStart(2, "0");
        fields.textContent = "Candidate fields only · pressure byte: " + hex(extraSample?.rawPressure) +
          " · temperature: " + (extraSample?.candidateTemperatureC == null ? "unavailable" : extraSample.candidateTemperatureC + " °C") +
          " · status: " + hex(extraSample?.rawStatus);
        extraTile.append(extraTitle, extraNote, raw, fields);
        slots.append(extraTile);
      }
    }
  } catch (error) {
    previousFaultRecords = null;
    previousSensorRecords = null;
    previousIdentifierRecords = null;
    status.textContent = "Scan failed: " + String(error);
  } finally {
    busy = false;
    update();
  }
});
