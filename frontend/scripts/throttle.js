const { invoke } = window.__TAURI__.core;
const { listen, emit } = window.__TAURI__.event;
const byId = id => document.getElementById(id);
const run = byId("throttle-scan");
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

function eligible() {
  return connection !== null && connection !== "DEMO MODE" && responding
    && vehicle?.candidate === true && !window.disconnectPending
    && !byId("record-responses").checked && !byId("replay-responses").checked;
}

function update() {
  run.disabled = busy || !eligible() || !confirm.checked;
  confirm.disabled = busy || !eligible();
  copy.disabled = busy || !report.value;
}

function invalidate() {
  ++generation;
  confirm.checked = false;
  readings.replaceChildren();
  checks.replaceChildren();
  responder.textContent = "";
  report.value = "";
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
  if (!busy) status.textContent = idleStatus();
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

run.addEventListener("click", async () => {
  if (run.disabled || !eligible()) return;
  const started = generation;
  const label = vehicle.label;
  busy = true;
  readings.replaceChildren();
  checks.replaceChildren();
  responder.textContent = "";
  report.value = "";
  status.textContent = "Scanning supported engine PIDs…";
  update();
  try {
    const snapshot = await invoke("throttle_scan_live", { confirmed: confirm.checked });
    if (started !== generation || !eligible()) {
      status.textContent = "Scan discarded: vehicle connection or scan prerequisites changed.";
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
    if (started === generation) {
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
  checks.replaceChildren();
      responder.textContent = "";
      report.value = "";
    }
    update();
  }
});

// Register both listeners before requesting a fresh status. The normal
// connection workflow supplies the decoded vehicle-details event.
Promise.all([listen("connection-status", onConnection), listen("vehicle-details", onVehicle)])
  .then(() => emit("get-connection-status"))
  .catch(error => { status.textContent = "Cannot initialize throttle panel: " + String(error); });
update();
