const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const byId = id => document.getElementById(id);
const run = byId("tpms-probe-run");
const confirm = byId("tpms-probe-confirm");
const copy = byId("tpms-probe-copy");
const output = byId("tpms-probe-output");
const status = byId("tpms-probe-status");
const slots = byId("tpms-slots");
let connection = null;
let supported = false;
let busy = false;
let generation = 0;
function update() {
  run.disabled = busy || !connection || connection === "DEMO MODE" || !supported || !confirm.checked;
  confirm.disabled = busy;
  copy.disabled = busy || !output.value;
}
function clearVehicle() {
  supported = false;
  confirm.checked = false;
  slots.replaceChildren();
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
  busy = true;
  slots.replaceChildren();
  output.value = "";
  status.textContent = "Reading TPMS and restoring ordinary OBD-II communication…";
  update();
  try {
    const trace = await invoke("tpms_scan_live", { confirmed: confirm.checked });
    const lines = ["Live TPMS candidate scan", "Protocol: " + (trace.protocol ?? "unknown"), ""];
    for (const entry of trace.entries) {
      lines.push("> " + entry.command, entry.response.replaceAll("\r", "\n") || "(empty)",
        entry.complete ? "[prompt received]" : "[incomplete: " + entry.error + "]", "");
    }
    if (trace.identification) lines.push("Identification: " + trace.identification.capturedPduHex,
      trace.identification.complete ? "Complete reply" : "Incomplete reply");
    if (trace.decodeError) lines.push("Decoder: " + trace.decodeError);
    if (trace.observation) lines.push(JSON.stringify(trace.observation, null, 2));
    lines.push(trace.outcome);
    output.value = lines.join("\n");
    status.textContent = trace.outcome;
    // Retain historical transcript after a disconnect, but never attach
    // measurements to a changed vehicle connection.
    if (started === generation && !trace.reconnectRequired && trace.candidatePressuresPsi) {
      trace.candidatePressuresPsi.forEach((psi, i) => {
        const tile = document.createElement("div");
        tile.className = "tpms-slot";
        const title = document.createElement("h3");
        title.textContent = "Sensor slot " + (i + 1);
        const value = document.createElement("p");
        value.className = "tpms-value";
        value.textContent = psi + " candidate PSI · " + (psi * 6.894757293168).toFixed(1) + " kPa";
        tile.append(title, value);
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
