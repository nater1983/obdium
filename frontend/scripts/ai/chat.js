// AI Mechanic screen: a chat with the offline model that automatically
// attaches the car's current trouble codes and live readings.

import { ask, cancel, onStatus, refreshStatus, warmUp, getStatus } from "./client.js";
import { carContext, systemPrompt } from "./context.js";
import { renderMarkdown } from "./markdown.js";
import { ai } from "./strings.js";
import { getCurrentCodes, getExplainLanguage, getExplainMode } from "../explain/panel.js";
import { LOCALES } from "../explain/engine.js";

const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );

// Quick questions. The label is localized; the instruction to the model
// stays in English (the system prompt sets the answer language).
const CHIPS = [
  {
    id: "health",
    label: "chipHealth",
    prompt:
      "Give me a quick health check of this car from its trouble codes and live readings. " +
      "Point out anything abnormal, how serious it is, and what to do next.",
  },
  {
    id: "codes",
    label: "chipCodes",
    prompt:
      "Explain each of my trouble codes in one or two lines, then say which to fix first and why. " +
      "Point out if several codes likely share one root cause.",
  },
  {
    id: "safe",
    label: "chipSafe",
    prompt:
      "Based on this data, is it safe to keep driving this car right now? " +
      "Start with Yes, Yes with care, or No, then give the reasons.",
  },
  {
    id: "live",
    label: "chipLive",
    prompt:
      "Go through my live readings. Say which look normal and which look unusual for the engine state they show, and why.",
  },
];

const HISTORY_LIMIT = 6; // earlier turns sent back to the model

const screen = document.getElementById("ai-assistant");
const log = document.getElementById("ai-log");
const form = document.getElementById("ai-form");
const input = document.getElementById("ai-text");
const sendBtn = document.getElementById("ai-send");
const stopBtn = document.getElementById("ai-stop");
const newBtn = document.getElementById("ai-new");
const useData = document.getElementById("ai-use-data");
const chipsEl = document.getElementById("ai-chips");
const statusEl = document.getElementById("ai-status");
const sidebarBtn = document.querySelector('.sidebar-button[data-screen="ai-assistant"]');

/** [{role:"user"|"assistant", content}] without the car data block. */
let history = [];
let busy = false;
/** Bumped by "New chat" so a late answer from the old chat is ignored. */
let chatGen = 0;

// ---------- Status ----------

function renderStatus(st) {
  if (!statusEl) return;
  const state = st.state || "unknown";
  const label = {
    unknown: ai("statusChecking"),
    starting: ai("statusStarting"),
    ready: ai(st.loaded ? "statusLoaded" : "statusReady"),
    "no-server": ai("statusNoServer"),
    "no-model": ai("statusNoModel"),
  }[state];
  const help = state === "no-server" ? ai("helpNoServer") : state === "no-model" ? ai("helpNoModel") : "";
  statusEl.className = `ai-status st-${state}`;
  statusEl.innerHTML = `
    <i></i><span>${esc(label)}</span>
    ${st.model ? `<code>${esc(st.model)}</code>` : ""}
    ${help ? `<em>${esc(help)}</em>` : ""}`;
}

onStatus(renderStatus);

// ---------- Messages ----------

function scrollToEnd(force = false) {
  const nearEnd = log.scrollHeight - log.scrollTop - log.clientHeight < 120;
  if (force || nearEnd) log.scrollTop = log.scrollHeight;
}

function welcomeHTML() {
  return `
    <div class="ai-welcome">
      <div class="ai-welcome-icon">${SPARK}</div>
      <h3>${esc(ai("welcomeTitle"))}</h3>
      <p>${esc(ai("welcomeBody"))}</p>
      <p class="ai-muted ai-small">${esc(ai("speedNote"))}</p>
    </div>`;
}

function renderEmpty() {
  if (!history.length && !busy) log.innerHTML = welcomeHTML();
}

function addBubble(role, html) {
  log.querySelector(".ai-welcome")?.remove();
  const el = document.createElement("div");
  el.className = `ai-msg ai-${role}`;
  el.innerHTML = `
    <div class="ai-who">${esc(ai(role === "user" ? "you" : "ai"))}</div>
    <div class="ai-bubble">${html}</div>
    <div class="ai-meta"></div>`;
  log.appendChild(el);
  scrollToEnd(true);
  return el;
}

function setBusy(on) {
  busy = on;
  sendBtn.disabled = on;
  stopBtn.style.display = on ? "" : "none";
  chipsEl.querySelectorAll("button").forEach((b) => (b.disabled = on));
}

function send(question, { label } = {}) {
  question = question.trim();
  if (!question || busy) return;

  const lang = getExplainLanguage();
  const mode = getExplainMode();
  const withData = useData.checked;

  addBubble("user", esc(label || question).replace(/\n/g, "<br>"));
  const reply = addBubble("assistant", "");
  const bubble = reply.querySelector(".ai-bubble");
  const meta = reply.querySelector(".ai-meta");

  const content = withData
    ? `${carContext({ codes: getCurrentCodes() })}\n\nQuestion: ${question}`
    : question;

  const messages = [
    { role: "system", content: systemPrompt(lang, mode) },
    ...history.slice(-HISTORY_LIMIT),
    { role: "user", content },
  ];
  history.push({ role: "user", content: question });

  const gen = chatGen;
  let text = "";
  let scheduled = false;
  const started = Date.now();
  const loadedAtStart = getStatus().loaded;
  const tick = () => {
    if (text) return;
    const s = Math.round((Date.now() - started) / 1000);
    bubble.innerHTML = `<p class="ai-wait"><span class="ai-spinner"></span>${esc(
      ai(loadedAtStart ? "waiting" : "waitingLoad", { s }),
    )}</p>`;
  };
  tick();
  const timer = setInterval(tick, 1000);

  setBusy(true);
  ask(messages, {
    maxTokens: 400,
    onToken(t) {
      text += t;
      if (scheduled) return;
      scheduled = true;
      requestAnimationFrame(() => {
        scheduled = false;
        bubble.innerHTML = renderMarkdown(text) + `<span class="ai-caret"></span>`;
        scrollToEnd();
      });
    },
    onDone(d) {
      clearInterval(timer);
      setBusy(false);
      if (gen !== chatGen) return;
      requestAnimationFrame(() => {
        bubble.innerHTML = text ? renderMarkdown(text) : "";
        if (d.ok) {
          meta.textContent = ai("stats", { s: Math.round(d.seconds) });
        } else if (d.cancelled) {
          meta.textContent = ai("stopped");
        } else {
          bubble.innerHTML += `<p class="ai-error">${esc(ai("error", { e: d.error || "?" }))}</p>`;
        }
        if (text) history.push({ role: "assistant", content: text });
        else history.pop(); // drop the unanswered question
        scrollToEnd();
        refreshStatus(false);
      });
    },
  });
}

// ---------- Static text & language ----------

function renderChips() {
  chipsEl.innerHTML = CHIPS.map(
    (c) => `<button type="button" class="ai-chip" data-chip="${c.id}">${esc(ai(c.label))}</button>`,
  ).join("");
  chipsEl.querySelectorAll("button").forEach((b) => {
    b.disabled = busy;
    b.addEventListener("click", () => askChip(b.dataset.chip));
  });
}

function applyText() {
  const lang = getExplainLanguage();
  const dir = LOCALES[lang]?.meta?.dir || "ltr";
  screen.setAttribute("dir", dir);
  document.getElementById("ai-header").textContent = ai("title");
  document.getElementById("ai-sub").textContent = ai("sub");
  document.getElementById("ai-use-data-label").textContent = ai("useData");
  input.placeholder = ai("placeholder");
  sendBtn.textContent = ai("ask");
  stopBtn.textContent = ai("stop");
  newBtn.textContent = ai("newChat");
  if (sidebarBtn) sidebarBtn.dataset.tooltip = ai("tip");
  const health = document.getElementById("ai-health-btn");
  if (health) health.querySelector("span").textContent = ai("healthBtn");
  const codes = document.getElementById("dtc-ai-button");
  if (codes) codes.querySelector("span").textContent = ai("codesBtn");
  document.getElementById("ai-disclaimer").textContent = ai("disclaimer");
  renderChips();
  renderStatus(getStatus());
  if (!history.length && !busy) renderEmpty();
}

window.addEventListener("obdium-language", applyText);

// ---------- Navigation ----------

function openScreen() {
  sidebarBtn?.click();
}

export function askChip(id) {
  const chip = CHIPS.find((c) => c.id === id);
  if (!chip) return;
  if (screen.style.display === "none") openScreen();
  send(chip.prompt, { label: ai(chip.label) });
}

sidebarBtn?.addEventListener("click", () => {
  refreshStatus(true);
  // Load the model while the user reads the screen or types.
  const st = getStatus();
  if (st.state !== "ready" || !st.loaded) warmUp();
  setTimeout(() => input.focus(), 50);
});

document.getElementById("ai-health-btn")?.addEventListener("click", () => askChip("health"));
document.getElementById("dtc-ai-button")?.addEventListener("click", () => askChip("codes"));

// ---------- Input ----------

form.addEventListener("submit", (e) => {
  e.preventDefault();
  const q = input.value;
  if (!q.trim() || busy) return;
  input.value = "";
  autoGrow();
  send(q);
});

input.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    form.requestSubmit();
  }
});

function autoGrow() {
  input.style.height = "auto";
  input.style.height = Math.min(input.scrollHeight, 140) + "px";
}
input.addEventListener("input", autoGrow);

stopBtn.addEventListener("click", () => cancel());

newBtn.addEventListener("click", () => {
  if (busy) cancel();
  chatGen++;
  history = [];
  log.innerHTML = "";
  busy = false;
  setBusy(false);
  renderEmpty();
});

const SPARK = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z"/><path d="M20 3v4"/><path d="M22 5h-4"/></svg>`;

setBusy(false);
applyText();
refreshStatus(false);
