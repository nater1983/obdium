// Builds the short, factual description of the car that is sent to the AI
// with each question: vehicle, trouble codes and the most useful live
// readings. It is kept compact on purpose: the laptop reads about ten
// prompt tokens per second, so every extra line costs the user time.

import { classify } from "../explain/engine.js";

const LANG_NAMES = {
  en: "English",
  es: "Spanish",
  fa: "Persian (Farsi)",
  zh: "Simplified Chinese",
  ru: "Russian",
};

// Readings that matter most for diagnosis, in priority order.
const PRIORITY = [
  /^Engine Speed$/,
  /^Vehicle Speed$/,
  /^Coolant Temp/,
  /^Engine Load$/,
  /^Short Term Fuel Trim/,
  /^Long Term Fuel Trim/,
  /^MAF Airflow Rate$/,
  /^Intake Manifold Abs/,
  /^Intake Air Temp/,
  /^Control Module Voltage$/,
  /^Timing Advance$/,
  /^Throttle Pos|^Abs\. Throttle Pos|Relative Throttle/,
  /^Engine Oil (Temp|Pressure)/,
  /^Fuel (Pressure|Rail Pressure)$/,
  /^O2 Sensor \(\d\) Voltage \(1\)|O2 Sensor \(\d\) STFT/,
  /^Catalyst Temp/,
  /^Boost Gauge Pressure$/,
  /^Fuel Tank Level|Fuel Level/,
  /^Ambient Air Temp/,
  /^Dist\. With Check Engine Light|^Dist\. Since Codes Cleared|^Warm-Ups Since Codes Cleared/,
  /^Odometer$/,
];
const MAX_READINGS = 16;

export function languageName(lang) {
  return LANG_NAMES[lang] || "English";
}

export function vehicleName() {
  const t = document.querySelector(".car-model")?.textContent?.trim() || "";
  return t && t !== "UNAVAILABLE" ? t : "";
}

export function isDemo() {
  return window.connectionPort === "DEMO MODE";
}

export function isConnected() {
  return Boolean(window.connected);
}

/** Current dashboard readings: [{name, value, unit}] for sensors with data. */
export function liveReadings({ all = false } = {}) {
  const cards = [...document.querySelectorAll("#dashboard-cards .card")];
  const readings = [];
  for (const card of cards) {
    const name = card.dataset.name || card.querySelector("h3")?.textContent?.trim();
    const valueEl = card.querySelector(".value");
    if (!name || !valueEl) continue;
    const unit = valueEl.querySelector(".unit")?.textContent?.trim() || "";
    const text = [...valueEl.childNodes]
      .filter((n) => n.nodeType === Node.TEXT_NODE)
      .map((n) => n.textContent)
      .join("")
      .trim();
    if (!text || /^N\/A$/i.test(text)) continue;
    const num = Number(text);
    const value = Number.isFinite(num) ? String(Math.round(num * 100) / 100) : text;
    readings.push({ name, value, unit });
  }
  if (all) return readings;

  const ranked = [];
  for (const re of PRIORITY) {
    for (const r of readings) {
      if (re.test(r.name) && !ranked.includes(r)) ranked.push(r);
    }
  }
  return ranked.slice(0, MAX_READINGS);
}

function codeLine(dtc) {
  const info = classify(dtc.name, dtc.description);
  const state = dtc.manual ? "manual (unverified)" : dtc.status?.toLowerCase() || (dtc.permanant ? "permanent" : "stored");
  return `${dtc.name} "${dtc.description}" (${state}, severity ${info.severity})`;
}

/**
 * Text block describing the car. `focus` is a code the question is about;
 * it is listed first.
 */
export function carContext({ codes = [], focus = null, includeReadings = true } = {}) {
  const lines = [];
  const vehicle = vehicleName();
  if (isDemo()) {
    lines.push("Connection: DEMO MODE. All data below is simulated, not from a real car.");
  } else if (!isConnected()) {
    lines.push("Connection: no car connected right now.");
  }
  lines.push(`Vehicle: ${vehicle || "unknown make/model"}`);

  const ordered = focus
    ? [...codes.filter((c) => c.name === focus.name), ...codes.filter((c) => c.name !== focus.name)]
    : codes;
  if (focus && !ordered.some((c) => c.name === focus.name)) ordered.unshift(focus);
  lines.push(
    ordered.length
      ? `Trouble codes (${ordered.length}): ${ordered.slice(0, 8).map(codeLine).join("; ")}`
      : "Trouble codes: none read yet (the user may not have scanned).",
  );

  if (includeReadings) {
    const r = liveReadings();
    lines.push(
      r.length
        ? `Live readings: ${r.map((x) => `${x.name} ${x.value}${x.unit ? " " + x.unit : ""}`).join("; ")}`
        : "Live readings: none available.",
    );
  }
  return lines.join("\n");
}

/** The fixed instructions. Kept identical between questions so Ollama can
 *  reuse its cache of them. */
export function systemPrompt(lang, mode) {
  const audience =
    mode === "mechanic"
      ? "The user is a mechanic. Be technical: name components, expected values and test procedures."
      : "The user is a car owner, not a mechanic. Use plain words and explain any technical term.";
  return [
    "You are the AI mechanic built into OBDium, a car diagnostic app. You run offline on the user's laptop.",
    "You get the car's OBD-II data from the app with each question.",
    audience,
    "Rules:",
    "- Be brief and practical: short bullet points, under 170 words unless asked for more.",
    "- Put the most likely cause first. Base it on the codes and readings given.",
    "- Only use the data provided. Never invent readings, codes or vehicle details. If something needed is missing, say what to check.",
    "- Say clearly when it is unsafe to keep driving (for example flashing check-engine light, overheating, low oil pressure, brake or airbag faults).",
    "- If the data is from demo mode, mention once that it is simulated.",
    `- Always answer in ${languageName(lang)}.`,
  ].join("\n");
}
