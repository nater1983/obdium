// UI for the trouble-code list and the explanation drawer.

import {
  explain,
  summarize,
  uiString,
  LOCALES,
  LANGUAGE_ORDER,
  MODES,
} from "./engine.js";
import { aiTakeHTML, bindAiTake } from "../ai/dtc.js";

const PREFS_KEY = "explainPrefs";

const prefs = (() => {
  try {
    const p = JSON.parse(localStorage.getItem(PREFS_KEY)) || {};
    return {
      lang: LOCALES[p.lang] ? p.lang : "en",
      mode: MODES.includes(p.mode) ? p.mode : "enthusiast",
    };
  } catch {
    return { lang: "en", mode: "enthusiast" };
  }
})();

function savePrefs() {
  localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
}

const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );

let currentCodes = [];
let openCode = null;
let openStatus = null;

// ---------- Drawer ----------

const drawer = document.createElement("aside");
drawer.className = "explain-drawer";
drawer.setAttribute("aria-hidden", "true");
const scrim = document.createElement("div");
scrim.className = "explain-scrim";
document.body.append(scrim, drawer);

scrim.addEventListener("click", closeExplanation);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && drawer.classList.contains("open")) closeExplanation();
});

function controlsHTML() {
  const langs = LANGUAGE_ORDER.map(
    (l) =>
      `<button class="lang-pill ${l === prefs.lang ? "active" : ""}" data-lang="${l}" title="${esc(LOCALES[l].meta.name)}">${esc(LOCALES[l].meta.native)}</button>`,
  ).join("");
  const modes = MODES.map(
    (m) => `
      <button class="mode-btn ${m === prefs.mode ? "active" : ""}" data-mode="${m}">
        <span class="mode-icon">${m === "mechanic" ? ICONS.wrench : ICONS.car}</span>
        <span class="mode-text">
          <span class="mode-name">${esc(uiString(prefs.lang, m === "mechanic" ? "modeMechanic" : "modeEnthusiast"))}</span>
          <span class="mode-hint">${esc(uiString(prefs.lang, m === "mechanic" ? "modeMechanicHint" : "modeEnthusiastHint"))}</span>
        </span>
      </button>`,
  ).join("");
  return `
    <div class="explain-controls">
      <div class="control-label">${esc(uiString(prefs.lang, "audience"))}</div>
      <div class="mode-switch">${modes}</div>
      <div class="control-label">${esc(uiString(prefs.lang, "language"))}</div>
      <div class="lang-switch">${langs}</div>
    </div>`;
}

function sectionHTML(s) {
  const body = Array.isArray(s.body) ? s.body : [s.body];
  let inner;
  if (s.kind === "list") {
    inner = `<ul class="x-list">${body.map((b) => `<li>${esc(b)}</li>`).join("")}</ul>`;
  } else if (s.kind === "steps") {
    inner = `<ol class="x-steps">${body.map((b) => `<li>${esc(b)}</li>`).join("")}</ol>`;
  } else {
    inner = `<p>${esc(body.join(" "))}</p>`;
  }
  return `<section class="x-section x-${s.kind}"><h4>${esc(s.title)}</h4>${inner}</section>`;
}

function renderDrawer() {
  const dtc = currentCodes.find((c) => c.name === openCode && (!openStatus || c.status === openStatus));
  if (!dtc) return;
  const x = explain(dtc, prefs.lang, prefs.mode);

  drawer.setAttribute("dir", x.dir);
  drawer.style.setProperty("--dsev", `var(--${x.severity})`);
  drawer.style.setProperty("--hsev", `var(--${x.severity})`);
  drawer.setAttribute("lang", x.lang);
  drawer.innerHTML = `
    <header class="explain-head">
      <div class="explain-head-top">
        <span class="code-chip sev-${x.severity}">${esc(x.code)}</span>
        <span class="badge sev-${x.severity}"><i></i>${esc(uiString(prefs.lang, "severity"))}: ${esc(x.severityLabel)}</span>
        <span class="badge status ${dtc.permanant ? "permanent" : ""}">${esc(dtc.status === "PENDING" ? "Pending" : x.statusLabel)}</span>
        <button class="btn primary explain-plan">${ICONS.wrench}<span>${esc(planLabel())}</span></button>
        <button class="icon-btn explain-close" title="${esc(uiString(prefs.lang, "close"))}">${ICONS.close}</button>
      </div>
      <h2>${esc(x.title)}</h2>
      <div class="explain-fault">${esc(x.faultLabel)}</div>
      <div class="official" dir="ltr" lang="en">
        <span>${esc(uiString(prefs.lang, "officialDescription"))}</span>
        ${esc(x.officialDescription)}
      </div>
    </header>
    ${controlsHTML()}
    <div class="explain-body" data-mode="${x.mode}">
      ${
        x.mode === "mechanic"
          ? `<dl class="facts">${x.facts.map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join("")}</dl>`
          : ""
      }
      ${aiTakeHTML(dtc, x.lang, x.mode)}
      ${x.sections.map(sectionHTML).join("")}
      <p class="disclaimer">${esc(uiString(prefs.lang, "disclaimer"))}</p>
    </div>`;

  bindAiTake(drawer, dtc, currentCodes, x.lang, x.mode);
  drawer.querySelector(".explain-close").addEventListener("click", closeExplanation);
  drawer.querySelector(".explain-plan").addEventListener("click", () => {
    closeExplanation();
    window.openRepairPlanner?.(dtc.name);
  });
  drawer.querySelectorAll(".mode-btn").forEach((b) =>
    b.addEventListener("click", () => {
      prefs.mode = b.dataset.mode;
      savePrefs();
      renderDrawer();
    }),
  );
  drawer.querySelectorAll("[data-lang]").forEach((b) =>
    b.addEventListener("click", () => setExplainLanguage(b.dataset.lang)),
  );
}

export function openExplanation(code, status = null) {
  openCode = code;
  openStatus = status;
  if (!currentCodes.some((c) => c.name === code && (!status || c.status === status))) return;
  renderDrawer();
  drawer.classList.add("open");
  scrim.classList.add("open");
  drawer.setAttribute("aria-hidden", "false");
  drawer.scrollTop = 0;
}

export function closeExplanation() {
  drawer.classList.remove("open");
  scrim.classList.remove("open");
  drawer.setAttribute("aria-hidden", "true");
  openCode = null;
  openStatus = null;
}

// ---------- List ----------

// The upstream DTC screen owns filtering, scan/export, and cloud explanations.
// Keep only a snapshot of its codes for the independent local explanation drawer.
export function setCurrentCodes(codes) {
  currentCodes = Array.isArray(codes) ? codes : [];
  if (openCode && !currentCodes.some((c) => c.name === openCode && (!openStatus || c.status === openStatus))) closeExplanation();
  else if (openCode) renderDrawer();
  window.dispatchEvent(new CustomEvent("obdium-codes", { detail: currentCodes }));
}

export function setExplainLanguage(lang) {
  if (!LOCALES[lang]) return;
  prefs.lang = lang;
  savePrefs();
  if (openCode) renderDrawer();
  window.dispatchEvent(new CustomEvent("obdium-language", { detail: lang }));
}

export function getExplainLanguage() {
  return prefs.lang;
}

export function getExplainMode() {
  return prefs.mode;
}

/** The trouble codes from the last scan (used by the AI mechanic). */
export function getCurrentCodes() {
  return currentCodes;
}

// Label for the "open repair plan" button (kept here to avoid an import cycle).
const PLAN_LABEL = { en: "Repair plan", es: "Plan de reparación", fa: "برنامه تعمیر", zh: "维修计划", ru: "План ремонта" };
function planLabel() {
  return PLAN_LABEL[prefs.lang] || PLAN_LABEL.en;
}

const ICONS = {
  close: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg>`,
  wrench: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>`,
  car: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 17h2c.6 0 1-.4 1-1v-3c0-.9-.7-1.7-1.5-1.9C18.7 10.6 16 10 16 10s-1.3-1.4-2.2-2.3c-.5-.4-1.1-.7-1.8-.7H5c-.6 0-1.1.4-1.4.9l-1.4 2.9A3.7 3.7 0 0 0 2 12v4c0 .6.4 1 1 1h2"/><circle cx="7" cy="17" r="2"/><path d="M9 17h6"/><circle cx="17" cy="17" r="2"/></svg>`,
  sparkle: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z"/></svg>`,
  shield: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>`,
};

