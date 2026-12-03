const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const byId = (id) => document.getElementById(id);
const profile = byId("tpms-profile");
const previewButton = byId("tpms-preview");
const resetButton = byId("tpms-reset");
const inspectButton = byId("tpms-inspect");
const slots = byId("tpms-slots");
const previewStatus = byId("tpms-preview-status");
const adapterStatus = byId("tpms-adapter-status");
let previewGeneration = 0;
let inspectionGeneration = 0;
let inspecting = false;
let connection = null;

function clearPreview() {
  ++previewGeneration;
  slots.replaceChildren();
  previewStatus.textContent = "No reference data loaded.";
  byId("tpms-faults").textContent = "No reference data loaded.";
  byId("tpms-capability").textContent = "Live transport unverified; writes disabled.";
  previewButton.disabled = false;
}
profile.addEventListener("change", clearPreview);
resetButton.addEventListener("click", clearPreview);

function addText(parent, tag, value, className) {
  const element = document.createElement(tag);
  element.textContent = value;
  if (className) element.className = className;
  parent.append(element);
}
function renderSlot(sample) {
  const tile = document.createElement("div");
  tile.className = "tpms-slot";
  addText(tile, "h3", "Sensor slot " + sample.slot);
  addText(tile, "p", sample.pressurePsi == null ? "Pressure: unavailable" :
    sample.pressurePsi + " PSI · " + sample.pressureKpa.toFixed(1) + " kPa", "tpms-value");
  addText(tile, "p", "Sensor ID: " + (sample.sensorId ?? "Unavailable"));
  addText(tile, "p", "Temperature (candidate): " + (sample.candidateTemperatureC == null ?
    "Unavailable" : sample.candidateTemperatureC + " °C"));
  addText(tile, "p", sample.candidateStatus ?? "Status: unavailable", "tpms-muted");
  slots.append(tile);
}
previewButton.addEventListener("click", async () => {
  clearPreview();
  const generation = previewGeneration;
  previewButton.disabled = true;
  previewStatus.textContent = "Decoding offline reference…";
  try {
    const data = await invoke("tpms_preview", { profile: profile.value });
    if (generation !== previewGeneration) return;
    previewStatus.textContent = data.source + " Module: " + data.module;
    data.slots.forEach(renderSlot);
    byId("tpms-faults").textContent = data.faultsAvailable ?
      (data.faults.join(" · ") || "No faults in reference reply") : "Unavailable in this reference";
    byId("tpms-capability").textContent = "Backend: " + data.liveRead + " / " + data.liveWrite;
  } catch (error) {
    if (generation === previewGeneration) {
      slots.replaceChildren();
      previewStatus.textContent = "Offline preview failed: " + String(error);
      byId("tpms-faults").textContent = "Unavailable";
    }
  } finally {
    if (generation === previewGeneration) previewButton.disabled = false;
  }
});

function updateInspectButton() {
  inspectButton.disabled = inspecting || !connection || connection === "DEMO MODE";
}
listen("connection-status", ({ payload }) => {
  const next = payload.connected ? (payload.serialPort || null) : null;
  if (next !== connection || !payload.connected) {
    ++inspectionGeneration;
    adapterStatus.textContent = "Adapter inspection has not been requested.";
    byId("tpms-vehicle").textContent = "Connected vehicle identity: unknown";
  }
  connection = next;
  byId("tpms-connection").textContent = connection ?
    "Adapter: " + connection + (payload.vehicleResponding === false ? " (vehicle not responding)" : "") :
    "Not connected";
  updateInspectButton();
});
listen("vehicle-details", ({ payload }) => {
  if (!connection || connection === "DEMO MODE") return;
  byId("tpms-vehicle").textContent = "Decoded vehicle: " +
    [payload.year, payload.make, payload.model].filter(Boolean).join(" ") +
    " (not verified for TPMS)";
});
inspectButton.addEventListener("click", async () => {
  if (inspectButton.disabled) return;
  const generation = ++inspectionGeneration;
  inspecting = true;
  updateInspectButton();
  adapterStatus.textContent = "Inspecting adapter (ATI / ATDPN)…";
  try {
    const result = await invoke("tpms_inspect_adapter");
    if (generation !== inspectionGeneration) return;
    adapterStatus.textContent = result.version + " · Protocol " +
      result.protocol.toString(16).toUpperCase() +
      (result.automatic ? " (automatic)" : " (fixed)") +
      " · Module access not verified";
  } catch (error) {
    if (generation === inspectionGeneration) {
      adapterStatus.textContent = "Inspection failed: " + String(error) +
        ". If busy, retry when polling is idle.";
    }
  } finally {
    inspecting = false;
    updateInspectButton();
  }
});


// Historical live transcript: never merge into the offline preview.
const probeConfirm = byId("tpms-probe-confirm");
const probeKind = byId("tpms-probe-kind");
const probeRun = byId("tpms-probe-run");
const probeClear = byId("tpms-probe-clear");
const probeCopy = byId("tpms-probe-copy");
const probeOutput = byId("tpms-probe-output");
const probeStatus = byId("tpms-probe-status");
let probeBusy = false;
let fixedProtocol = null;

function updateProbeButton() {
  probeRun.disabled = probeBusy || !probeConfirm.checked || !connection ||
    connection === "DEMO MODE" || fixedProtocol !== 6;
  probeKind.disabled = probeBusy;
  probeClear.disabled = probeBusy;
  probeCopy.disabled = probeBusy || !probeOutput.value;
}
probeConfirm.addEventListener("change", updateProbeButton);
listen("connection-status", ({ payload }) => {
  fixedProtocol = payload.connected ? Number(payload.protocol) : null;
  if (!payload.connected) probeConfirm.checked = false;
  updateProbeButton();
});
probeClear.addEventListener("click", () => {
  probeOutput.value = "";
  probeStatus.textContent = "No live trace captured.";
  updateProbeButton();
});
probeCopy.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(probeOutput.value);
    probeStatus.textContent = "Trace copied. Reconnect normally if disconnected.";
  } catch (_) {
    probeOutput.focus();
    probeOutput.select();
    probeStatus.textContent = "Select and copy the trace with Ctrl+C.";
  }
});
probeRun.addEventListener("click", async () => {
  if (probeRun.disabled) return;
  probeBusy = true;
  const port = connection;
  updateProbeButton();
  probeOutput.value = "";
  probeStatus.textContent = "Running one-shot experimental read. Do not drive.";
  try {
    const trace = await invoke("tpms_probe_compass", { confirmed: probeConfirm.checked, probe: probeKind.value });
    const lines = ["LIVE EXPERIMENTAL CAPTURE (not verified TPMS)", "Adapter: " + port,
      "Probe: " + trace.probe, "Protocol: " + (trace.protocol ?? "unverified"), ""];
    for (const entry of trace.entries) {
      lines.push("> " + entry.command, entry.response.replaceAll("\r", "\n") || "(empty reply)");
      lines.push(entry.complete ? "[prompt received]" : "[incomplete: " + entry.error + "]", "");
    }
    if (trace.identification) {
      const id = trace.identification;
      lines.push("Identification response (WCM identity unverified): " + id.capturedPduHex,
        "Declared PDU length: " + id.declaredPduLength + " bytes",
        "Captured frames: " + id.frameCount,
        id.complete ? "Complete ISO-TP response" : "Incomplete ISO-TP response — not verified.");
    }
    if (trace.candidatePressuresPsi) {
      lines.push("Candidate reference-layout pressure bytes (PSI): " + trace.candidatePressuresPsi.join(", "),
        "Not verified for this vehicle; compare with a gauge.");
    }
    if (trace.observation) {
      lines.push("Generic reference observation (NOT verified):",
        JSON.stringify(trace.observation, null, 2));
    }
    if (trace.decodeError) lines.push("Generic decoder: " + trace.decodeError);
    lines.push(trace.outcome, "Reconnect normally before resuming diagnostics.");
    probeOutput.value = lines.join("\n");
    probeStatus.textContent = trace.outcome + " Reconnect normally.";
  } catch (error) {
    probeStatus.textContent = "Probe unavailable: " + String(error) + ". If disconnected, reconnect normally.";
  } finally {
    probeBusy = false;
    probeConfirm.checked = false;
    updateProbeButton();
  }
});
