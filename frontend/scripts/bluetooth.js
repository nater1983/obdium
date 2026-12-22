// Bluetooth panel on the Connection screen: shows whether the laptop's
// Bluetooth is on, searches for ELM327 adapters, pairs them and puts a
// paired adapter into the port selector. The backend side is
// backend/src/bluetooth.rs (events bt-get-status, bt-power, bt-scan,
// bt-pair, bt-forget; replies bt-status, bt-scan-progress, bt-result).

const { listen, emit } = window.__TAURI__.event;
import { addNotification } from "./features.js";

const SCAN_SECONDS = 15;

const ICON_BT = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m7 7 10 10-5 5V2l5 5L7 17"/></svg>`;
const ICON_OBD = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="7" width="18" height="10" rx="2"/><path d="M7 11h.01M10 11h.01M13 11h.01M16 11h.01M8.5 14h.01M11.5 14h.01M14.5 14h.01"/></svg>`;
const ICON_DEVICE = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="6" y="2" width="12" height="20" rx="2"/><path d="M11 18h2"/></svg>`;

const $ = (id) => document.getElementById(id);

let state = { available: false, powered: false, devices: [] };
let scanning = false;
let busyAddress = null;
let scanTimer = null;

function esc(text) {
  const d = document.createElement("div");
  d.textContent = text;
  return d.innerHTML;
}

function signalBars(rssi) {
  if (rssi === null || rssi === undefined) return "";
  const level = rssi > -60 ? 4 : rssi > -70 ? 3 : rssi > -80 ? 2 : 1;
  let bars = "";
  for (let i = 1; i <= 4; i++) {
    bars += `<i class="${i <= level ? "on" : ""}" style="height:${3 + i * 3}px"></i>`;
  }
  return `<span class="bt-signal" title="Signal ${rssi} dBm">${bars}</span>`;
}

function visibleDevices() {
  const showAll = $("bt-show-all").checked;
  return state.devices.filter((d) => showAll || d.likely_obd);
}

function renderRadio() {
  const chip = $("bt-radio");
  const power = $("bt-power");
  const search = $("bt-search");

  if (!state.available) {
    chip.textContent = "Not available";
    chip.className = "bt-chip off";
    power.hidden = true;
    search.disabled = true;
    return;
  }
  chip.textContent = state.powered ? "Bluetooth on" : "Bluetooth off";
  chip.className = "bt-chip " + (state.powered ? "on" : "off");
  power.hidden = state.powered;
  search.disabled = !state.powered || scanning;
  search.textContent = scanning ? "Searching…" : "Search for adapters";
}

function renderList() {
  const list = $("bt-list");
  const devices = visibleDevices();
  const hidden = state.devices.length - devices.length;

  $("bt-show-all-label").textContent =
    hidden > 0 ? `Show other Bluetooth devices (${hidden})` : "Show other Bluetooth devices";

  if (!devices.length) {
    list.innerHTML = `
      <div class="bt-empty">
        <div class="bt-empty-icon">${ICON_OBD}</div>
        <div>
          <strong>No Bluetooth OBD adapter yet</strong>
          <span>${
            state.powered
              ? "Plug the adapter into the car's OBD port, turn the ignition on, then press Search."
              : "Turn Bluetooth on to look for an adapter."
          }</span>
        </div>
      </div>`;
    return;
  }

  list.innerHTML = "";
  for (const d of devices) {
    const row = document.createElement("div");
    row.className = "bt-device" + (d.paired ? " paired" : "");

    const badges = [];
    if (d.paired) badges.push(`<span class="bt-badge ok">Paired</span>`);
    if (d.likely_obd) badges.push(`<span class="bt-badge obd">OBD adapter</span>`);
    if (!d.classic) badges.push(`<span class="bt-badge warn" title="Low-energy-only devices can't carry the serial link an ELM327 uses">Low energy · not supported</span>`);

    const working = busyAddress === d.address;
    let actions = "";
    if (working) {
      actions = `<span class="bt-working"><span class="bt-spinner"></span>Pairing… (tries PIN 1234, 0000, 6789)</span>`;
    } else if (d.paired) {
      actions = `<button class="btn primary bt-use">Use this adapter</button><button class="btn bt-forget" title="Remove pairing">Forget</button>`;
    } else if (d.classic) {
      actions = `<button class="btn primary bt-pair">Pair</button>`;
    }

    row.innerHTML = `
      <div class="bt-device-icon">${d.likely_obd ? ICON_OBD : ICON_DEVICE}</div>
      <div class="bt-device-main">
        <div class="bt-device-name">${esc(d.name)} ${signalBars(d.rssi)}</div>
        <div class="bt-device-addr">${esc(d.address)}</div>
        <div class="bt-badges">${badges.join("")}</div>
      </div>
      <div class="bt-device-actions">${actions}</div>`;

    row.querySelector(".bt-pair")?.addEventListener("click", () => {
      busyAddress = d.address;
      setMessage("");
      renderList();
      emit("bt-pair", { address: d.address });
    });
    row.querySelector(".bt-forget")?.addEventListener("click", () => {
      emit("bt-forget", { address: d.address });
    });
    row.querySelector(".bt-use")?.addEventListener("click", () => useAdapter(d));

    list.appendChild(row);
  }
}

function render() {
  renderRadio();
  renderList();
}

function setMessage(text, ok = true) {
  const m = $("bt-message");
  m.textContent = text;
  m.className = "bt-message " + (ok ? "ok" : "err");
  m.hidden = !text;
}

/** Put the adapter into the port selector, ready for Connect. */
function useAdapter(d) {
  if (window.connected) {
    setMessage("Disconnect first, then choose the adapter.", false);
    return;
  }
  const selected = $("serial-port-selected");
  selected.textContent = d.port;
  selected.dataset.value = d.port;
  $("baud-rate-selected").textContent = "0";
  setMessage(`Selected ${d.name}. Press Connect.`);
  $("btn-connect").focus();
  $("btn-connect").classList.add("bt-attention");
  setTimeout(() => $("btn-connect").classList.remove("bt-attention"), 2400);
}

function startScanCountdown() {
  let left = SCAN_SECONDS;
  const progress = $("bt-progress");
  const text = $("bt-progress-text");
  progress.hidden = false;
  text.textContent = `Searching nearby… ${left}s`;
  clearInterval(scanTimer);
  scanTimer = setInterval(() => {
    left = Math.max(0, left - 1);
    text.textContent = left > 0 ? `Searching nearby… ${left}s` : "Finishing…";
  }, 1000);
}

function stopScanCountdown() {
  clearInterval(scanTimer);
  $("bt-progress").hidden = true;
}

listen("bt-status", (event) => {
  state = event.payload;
  render();
});

listen("bt-scan-progress", (event) => {
  state.devices = event.payload;
  renderList();
});

listen("bt-result", (event) => {
  const { action, ok, message } = event.payload;
  if (action === "scan") {
    scanning = false;
    stopScanCountdown();
  }
  if (action === "pair") busyAddress = null;

  setMessage(message, ok);
  if (action === "pair" || action === "forget") {
    addNotification("BLUETOOTH", message);
    emit("get-serial-ports"); // refresh the port selector
  }
  render();
});

function init() {
  if (!$("bt-panel")) return;

  $("bt-search").addEventListener("click", () => {
    if (scanning) return;
    scanning = true;
    setMessage("");
    startScanCountdown();
    renderRadio();
    emit("bt-scan");
  });
  $("bt-power").addEventListener("click", () => emit("bt-power", { on: true }));
  $("bt-show-all").addEventListener("change", renderList);

  // refresh whenever the Connection screen is opened
  document
    .querySelectorAll('.sidebar-button[data-screen="connect-settings"]')
    .forEach((b) => b.addEventListener("click", () => emit("bt-get-status")));

  render();
  emit("bt-get-status");
}

if (document.readyState === "loading") {
  window.addEventListener("DOMContentLoaded", init);
} else {
  init();
}
