const { invoke } = window.__TAURI__.core;
const { listen, emit } = window.__TAURI__.event;
const byId = id => document.getElementById(id);
const run = byId("throttle-scan");
const pcm = byId("throttle-pcm");
const pcmResults = byId("throttle-pcm-results");
const confirm = byId("throttle-confirm");
const copy = byId("throttle-copy");
const report = byId("throttle-report");
const status = byId("throttle-status");
const readings = byId("throttle-readings");
const responder = byId("throttle-responder");
const checks = byId("throttle-checks");

let connection = null;
let vehicle = null;
let responding = false;
let busy = false;
let generation = 0;
let historicalPcmReport = false;

function eligible() {
  return connection !== null && connection !== "DEMO MODE" && responding
    && vehicle?.candidate === true && !window.disconnectPending
    && !byId("record-responses").checked && !byId("replay-responses").checked;
}

function update() {
  run.disabled = busy || !eligible() || !confirm.checked;
  pcm.disabled = run.disabled;
  confirm.disabled = busy || !eligible();
  copy.disabled = busy || !report.value;
}

function invalidate() {
  ++generation;
  confirm.checked = false;
  readings.replaceChildren();
  pcmResults.replaceChildren();
  checks.replaceChildren();
  responder.textContent = "";
  if (!historicalPcmReport) report.value = "";
}

function idleStatus() {
  if (!connection) return "Connect normally to begin.";
  if (connection === "DEMO MODE") return "Live scans are unavailable in demo mode.";
  if (!responding) return "Vehicle not responding. Check ignition.";
  if (!vehicle) return "Waiting for vehicle identification.";
  if (!vehicle.candidate) return "Live validation is limited to the 2014 Jeep Compass.";
  if (byId("record-responses").checked || byId("replay-responses").checked)
    return "Disable response recording and replay before scanning.";
  return "Confirm the parked vehicle to enable the read-only scan.";
}

async function onConnection({ payload }) {
  const next = payload.connected ? payload.serialPort || null : null;
  const nextResponding = next !== null && payload.vehicleResponding !== false;
  if (next !== connection) {
    vehicle = null;
    invalidate();
    byId("throttle-vehicle").textContent = "Waiting for vehicle identification";
  } else if (responding !== nextResponding) {
    invalidate();
  }
  connection = next;
  responding = nextResponding;
  byId("throttle-connection").textContent = next ? "Adapter: " + next : "Not connected";
  if (!busy) status.textContent = historicalPcmReport ? "Previous PCM failure report retained; copy before starting another scan." : idleStatus();
  update();
}

function onVehicle({ payload }) {
  if (!connection || connection === "DEMO MODE") return;
  const make = String(payload.make || "").trim().toLowerCase();
  const model = String(payload.model || "").trim().toLowerCase();
  const year = Number(payload.year);
  const label = [payload.year, payload.make, payload.model].filter(Boolean).join(" ");
  const identity = String(payload.vin || "") + "|" + year + "|" + make + "|" + model;
  if (vehicle?.identity !== identity) invalidate();
  vehicle = { identity, label, candidate: make === "jeep" && model === "compass" && year === 2014 };
  byId("throttle-vehicle").textContent = label || "Unknown vehicle";
  if (!busy) status.textContent = idleStatus();
  update();
}

confirm.addEventListener("change", update);
for (const id of ["record-responses", "replay-responses"]) {
  byId(id).addEventListener("change", () => {
    if (!eligible()) invalidate();
    if (!busy) status.textContent = idleStatus();
    update();
  });
}
byId("btn-disconnect").addEventListener("click", () => {
  invalidate();
  if (!busy) status.textContent = "Disconnecting…";
  update();
});

copy.addEventListener("click", async () => {
  if (copy.disabled) return;
  try { await navigator.clipboard.writeText(report.value); }
  catch (_) { report.closest("details").open = true; report.focus(); report.select(); }
});

function renderReading(reading) {
  const tile = document.createElement("div");
  tile.className = "throttle-reading";
  const title = document.createElement("h3");
  title.textContent = reading.name;
  const value = document.createElement("p");
  value.className = "throttle-value";
  const available = typeof reading.value === "number" && Number.isFinite(reading.value);
  const unit = reading.unit === "C" ? "°C" : reading.unit;
  const digits = unit === "V" ? 3 : unit === "%" ? 1 : unit === "rpm" ? 2 : 0;
  value.textContent = available ? reading.value.toFixed(digits) + " " + unit : "—";
  const detail = document.createElement("p");
  detail.className = "throttle-muted";
  const state = available ? "Read" : reading.supported === false ? "Unsupported"
    : reading.supported === true ? "No data" : "Support unknown";
  detail.textContent = reading.pid + " · " + state;
  tile.append(title, value, detail);
  return tile;
}

async function scan(inspectPcm) {
  if ((inspectPcm ? pcm : run).disabled || !eligible()) return;
  const started = generation;
  const label = vehicle.label;
  busy = true;
  readings.replaceChildren();
  pcmResults.replaceChildren();
  checks.replaceChildren();
  responder.textContent = "";
  report.value = "";
  historicalPcmReport = false;
  status.textContent = inspectPcm ? "Reading PCM identification and emissions faults…" : "Scanning supported engine PIDs…";
  update();
  try {
    const snapshot = await invoke(inspectPcm ? "throttle_inspect_pcm" : "throttle_scan_live", { confirmed: confirm.checked });
    if (inspectPcm && (snapshot.error || snapshot.reconnectRequired || started !== generation || !eligible())) {
      historicalPcmReport = true;
      report.value = JSON.stringify({ vehicle: label, capturedAt: new Date().toISOString(),
        ...snapshot, historical: true }, null, 2);
      status.textContent = "PCM scan stopped: " + (snapshot.error || "Connection changed") +
        (snapshot.reconnectRequired ? ". Reconnect before retrying." : ". Review the copied report.");
      report.closest("details").open = true;
      return;
    }
    if (started !== generation || !eligible()) {
      status.textContent = "Scan discarded: vehicle connection or scan prerequisites changed.";
      return;
    }
    if (inspectPcm) {
      if (!Array.isArray(snapshot.queries)) throw new Error("Invalid PCM report");
      for (const query of snapshot.queries) {
        const tile = document.createElement("div");
        tile.className = "throttle-reading";
        const title = document.createElement("h3");
        title.textContent = query.command + " · " + query.name;
        const state = document.createElement("p");
        state.textContent = query.state;
        tile.append(title, state);
        for (const source of query.responders) {
          const value = document.createElement("p");
          value.className = "throttle-muted";
          value.textContent = source.responder + ": " + (source.values.length ? source.values.join(", ") : "No codes reported by this responder");
          tile.append(value);
        }
        pcmResults.append(tile);
      }
      report.value = JSON.stringify({ vehicle: label, capturedAt: new Date().toISOString(), ...snapshot }, null, 2);
      status.textContent = "Read-only PCM scan complete. Review individual response states.";
      return;
    }
    if (!Array.isArray(snapshot.readings)) throw new Error("Invalid diagnostic snapshot");
    responder.textContent = snapshot.responder;
    readings.replaceChildren(...snapshot.readings.map(renderReading));
    for (const check of snapshot.prerequisites ?? []) {
      const item = document.createElement("li");
      item.textContent = check.name + " — " + check.state + ": " + check.detail;
      checks.append(item);
    }
    const count = snapshot.readings.filter(r => typeof r.value === "number" && Number.isFinite(r.value)).length;
    report.value = JSON.stringify({ vehicle: label, capturedAt: new Date().toISOString(), ...snapshot }, null, 2);
    status.textContent = "Read-only scan complete: " + count + " of " + snapshot.readings.length + " measurements available.";
  } catch (error) {
    if (inspectPcm) {
      historicalPcmReport = true;
      report.value = JSON.stringify({ vehicle: label, capturedAt: new Date().toISOString(),
        error: String(error), historical: true }, null, 2);
      status.textContent = "PCM scan failed: " + String(error) + ". Copy the report.";
    } else if (started === generation) {
      status.textContent = "Scan failed: " + String(error) + ". Check connection before retrying.";
      report.value = JSON.stringify({ vehicle: label, error: String(error) }, null, 2);
    } else {
      status.textContent = "Scan ended after connection or prerequisites changed.";
    }
  } finally {
    busy = false;
    confirm.checked = false;
    if (!eligible()) {
      readings.replaceChildren();
  pcmResults.replaceChildren();
  checks.replaceChildren();
      responder.textContent = "";
      if (!historicalPcmReport) report.value = "";
    }
    update();
  }
}
run.addEventListener("click", () => scan(false));
pcm.addEventListener("click", () => scan(true));

// Register both listeners before requesting a fresh status. The normal
// connection workflow supplies the decoded vehicle-details event.
Promise.all([listen("connection-status", onConnection), listen("vehicle-details", onVehicle)])
  .then(() => emit("get-connection-status"))
  .catch(error => { status.textContent = "Cannot initialize throttle panel: " + String(error); });
update();
