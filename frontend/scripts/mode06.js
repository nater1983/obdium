// Mode 06: on-board monitoring test results reported by the vehicle ECUs.

const { listen, emit } = window.__TAURI__.event;
const { save } = window.__TAURI__.dialog;
const { writeFile } = window.__TAURI__.fs;

import { addNotification } from "./features.js";
import { registerSearch, rerunSearch } from "./search.js";

const summary = document.getElementById("mode06-summary");
const emptyMessage = document.getElementById("mode06-empty");
const tableWrap = document.getElementById("mode06-table-wrap");
const tableBody = document.getElementById("mode06-results");
const scanButton = document.getElementById("mode06-refresh");
const exportButton = document.getElementById("mode06-export");

let results = [];
let scanned = false;
let scanning = false;

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function hex(value, width = 2) {
  return "0x" + Number(value ?? 0).toString(16).toUpperCase().padStart(width, "0");
}

function monitorLabel(mid) {
  if (mid >= 0x01 && mid <= 0x10) {
    const sensor = mid - 1;
    return "O2 SENSOR B" + (Math.floor(sensor / 4) + 1) + "S" + ((sensor % 4) + 1);
  }
  if (mid >= 0x21 && mid <= 0x24) return "CATALYST BANK " + (mid - 0x20);
  if (mid >= 0x31 && mid <= 0x34) return "EGR BANK " + (mid - 0x30);
  if (mid >= 0x35 && mid <= 0x38) return "VVT BANK " + (mid - 0x34);
  if (mid === 0x39) return "EVAP LEAK 0.150 IN";
  if (mid === 0x3A) return "EVAP LEAK 0.090 IN";
  if (mid === 0x3B) return "EVAP LEAK 0.040 IN";
  if (mid === 0x3C) return "EVAP LEAK 0.020 IN";
  if (mid === 0x3D) return "PURGE FLOW";
  if (mid >= 0x41 && mid <= 0x50) {
    const sensor = mid - 0x41;
    return "O2 HEATER B" + (Math.floor(sensor / 4) + 1) + "S" + ((sensor % 4) + 1);
  }
  if (mid >= 0x61 && mid <= 0x64) return "HEATED CATALYST BANK " + (mid - 0x60);
  if (mid >= 0x71 && mid <= 0x74) return "SECONDARY AIR BANK " + (mid - 0x70);
  if (mid >= 0x81 && mid <= 0x84) return "FUEL SYSTEM BANK " + (mid - 0x80);
  if (mid === 0x85 || mid === 0x86) return "BOOST PRESSURE BANK " + (mid - 0x84);
  if (mid === 0x90 || mid === 0x91) return "NOX ADSORBER BANK " + (mid - 0x8F);
  if (mid === 0x98 || mid === 0x99) return "NOX CATALYST BANK " + (mid - 0x97);
  if (mid === 0xA1) return "GENERAL MISFIRE";
  if (mid >= 0xA2 && mid <= 0xAD) return "MISFIRE CYLINDER " + (mid - 0xA1);
  if (mid === 0xB0 || mid === 0xB1) return "PM FILTER BANK " + (mid - 0xAF);
  return null;
}

function formatNumber(value) {
  if (!Number.isFinite(value)) return "—";
  if (Number.isInteger(value)) return String(value);
  return value.toFixed(10).replace(/0+$/, "").replace(/\.$/, "");
}

function formatValue(result, field, rawField) {
  const value = result[field];
  if (typeof value === "number" && result.unit) {
    return formatNumber(value) + " " + result.unit;
  }
  return hex(result[rawField], 4);
}

function statusOf(result) {
  if (result.passed === true) return "pass";
  if (result.passed === false) return "fail";
  return "unscaled";
}

function createValueCell(result, field, rawField) {
  const cell = element("td", "mode06-value", formatValue(result, field, rawField));
  cell.title = "Raw value: " + hex(result[rawField], 4);
  return cell;
}

function createRow(result) {
  const row = element("tr", "mode06-row");
  const status = statusOf(result);
  row.dataset.status = status;

  row.append(
    element("td", "mode06-ecu", result.ecu || "HEADERS OFF"),
    element(
      "td",
      "mode06-id",
      hex(result.monitor_id) + (monitorLabel(result.monitor_id) ? " · " + monitorLabel(result.monitor_id) : ""),
    ),
    element("td", "mode06-id", hex(result.test_id)),
    element("td", "mode06-id", hex(result.unit_and_scaling_id)),
    createValueCell(result, "test_value", "test_value_raw"),
    createValueCell(result, "min_test_limit", "min_test_limit_raw"),
    createValueCell(result, "max_test_limit", "max_test_limit_raw"),
    element(
      "td",
      "mode06-status " + status,
      status === "pass" ? "WITHIN LIMITS" : status === "fail" ? "OUT OF RANGE" : "RAW ONLY",
    ),
  );

  return row;
}

function render() {
  const sorted = [...results].sort((a, b) =>
    (a.ecu || "").localeCompare(b.ecu || "") ||
    a.monitor_id - b.monitor_id ||
    a.test_id - b.test_id,
  );

  tableBody.replaceChildren(...sorted.map(createRow));
  tableWrap.style.display = sorted.length ? "" : "none";
  emptyMessage.style.display = sorted.length ? "none" : "";

  const pass = sorted.filter((result) => result.passed === true).length;
  const fail = sorted.filter((result) => result.passed === false).length;
  const rawOnly = sorted.length - pass - fail;
  const ecus = new Set(sorted.map((result) => result.ecu || "HEADERS OFF"));

  if (sorted.length) {
    summary.textContent =
      sorted.length + " TEST RECORDS FROM " + ecus.size + " ECU" + (ecus.size === 1 ? "" : "S") +
      " | " + pass + " WITHIN LIMITS | " + fail + " OUT OF RANGE | " + rawOnly + " RAW ONLY";
  } else if (scanned) {
    summary.textContent = "NO MODE 06 TEST RESULTS WERE REPORTED BY THE RESPONDING ECUS";
    emptyMessage.textContent =
      "NO SUPPORTED MODE 06 MONITORS OR TEST RESULTS WERE RETURNED. THIS CAN VARY BY ECU AND VEHICLE.";
  } else {
    summary.textContent = "READ THE ECU'S ON-BOARD MONITORING TEST RESULTS";
    emptyMessage.textContent =
      "CONNECT TO A VEHICLE, THEN SCAN FOR MODE 06 ON-BOARD TEST RESULTS.";
  }

  exportButton.disabled = sorted.length === 0;
  rerunSearch("mode06-tests");
}

registerSearch("mode06-tests", {
  placeholder: "SEARCH MODE 06 RESULTS",
  apply: (query) => {
    let matches = 0;
    for (const row of tableBody.children) {
      const match = row.textContent.toUpperCase().includes(query);
      row.style.display = match ? "" : "none";
      if (match) matches++;
    }
    return matches;
  },
});

listen("update-mode06-test-results", (event) => {
  results = event.payload ?? [];
  scanned = true;
  scanning = false;
  scanButton.disabled = false;
  scanButton.textContent = "SCAN";

  const pass = results.filter((result) => result.passed === true).length;
  const fail = results.filter((result) => result.passed === false).length;
  addNotification(
    "MODE 06 RESULTS",
    results.length + " test records received (" + pass + " within limits, " + fail + " out of range).",
  );
  render();
});

scanButton.addEventListener("click", () => {
  if (!window.connected) {
    emptyMessage.textContent = "CONNECT TO A VEHICLE FIRST, THEN SCAN.";
    return;
  }
  if (scanning) return;

  scanning = true;
  scanButton.disabled = true;
  scanButton.textContent = "SCANNING...";
  summary.textContent = "DISCOVERING SUPPORTED MONITORS AND READING TEST RESULTS...";
  emit("get-mode06-test-results");
});

exportButton.addEventListener("click", async () => {
  if (!results.length) return;

  const path = await save({
    title: "Save Mode 06 results",
    defaultPath: "mode06_test_results.json",
    filters: [{ name: "JSON", extensions: ["json"] }],
  });
  if (!path) return;

  const report = {
    capturedAt: new Date().toISOString(),
    protocol: window.connectionConfig?.protocol ?? null,
    results,
  };

  try {
    await writeFile(path, new TextEncoder().encode(JSON.stringify(report, null, 2)));
    addNotification("MODE 06 RESULTS", "Saved the Mode 06 test results.");
  } catch (error) {
    addNotification("MODE 06 RESULTS", "Could not save the file: " + error);
  }
});

render();
