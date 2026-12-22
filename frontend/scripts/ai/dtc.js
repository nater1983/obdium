// "AI mechanic's take" section in the trouble-code drawer. The answer is
// tailored to this car (other codes, live readings) and cached per code,
// language and audience, so reopening the drawer shows it instantly.

import { ask, cancel } from "./client.js";
import { carContext, systemPrompt } from "./context.js";
import { renderMarkdown } from "./markdown.js";
import { ai } from "./strings.js";

const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );

/** key -> { state: "running"|"done"|"error"|"stopped", text, error, started, seconds } */
const answers = new Map();
let timer = null;

const keyOf = (dtc, lang, mode) => `${dtc.name}|${lang}|${mode}`;

function bodyHTML(entry) {
  if (!entry) return `<p class="ai-hint">${esc(ai("dtcHint"))}</p>`;
  let html = entry.text ? `<div class="ai-md">${renderMarkdown(entry.text)}</div>` : "";
  if (entry.state === "running" && !entry.text) {
    const s = Math.round((Date.now() - entry.started) / 1000);
    html += `<p class="ai-wait"><span class="ai-spinner"></span>${esc(ai("waiting", { s }))}</p>`;
  } else if (entry.state === "running") {
    html += `<span class="ai-caret"></span>`;
  } else if (entry.state === "error") {
    html += `<p class="ai-error">${esc(ai("error", { e: entry.error }))}</p>`;
  } else if (entry.state === "stopped") {
    html += `<p class="ai-muted">${esc(ai("stopped"))}</p>`;
  } else if (entry.state === "done") {
    html += `<p class="ai-muted ai-small">${esc(ai("disclaimer"))}</p>`;
  }
  return html;
}

function actionsHTML(entry) {
  if (entry?.state === "running") {
    return `<button class="btn ai-take-stop">${esc(ai("stop"))}</button>`;
  }
  return `<button class="btn primary ai-take-ask">${SPARK}<span>${esc(ai(entry ? "dtcAgain" : "dtcAsk"))}</span></button>`;
}

export function aiTakeHTML(dtc, lang, mode) {
  const key = keyOf(dtc, lang, mode);
  const entry = answers.get(key);
  return `
    <section class="ai-take" data-key="${esc(key)}">
      <div class="ai-take-head">
        <h4>${SPARK}${esc(ai("dtcTake"))}</h4>
        <div class="ai-take-actions">${actionsHTML(entry)}</div>
      </div>
      <div class="ai-take-body">${bodyHTML(entry)}</div>
    </section>`;
}

function refresh(drawer, key) {
  const section = drawer.querySelector(".ai-take");
  if (!section || section.dataset.key !== key) return;
  const entry = answers.get(key);
  section.querySelector(".ai-take-body").innerHTML = bodyHTML(entry);
  const actions = section.querySelector(".ai-take-actions");
  const wantStop = entry?.state === "running";
  if (wantStop !== Boolean(actions.querySelector(".ai-take-stop"))) {
    actions.innerHTML = actionsHTML(entry);
    bindButtons(drawer, section.__args);
  }
}

function start(drawer, args) {
  const { dtc, codes, lang, mode } = args;
  const key = keyOf(dtc, lang, mode);
  const entry = { state: "running", text: "", error: null, started: Date.now() };
  answers.set(key, entry);

  const question =
    `${carContext({ codes, focus: dtc })}\n\n` +
    `Question: Explain trouble code ${dtc.name} ("${dtc.description}") for this car. ` +
    `Use these bold headings: **What it means** (1-2 sentences), ` +
    `**Likely causes** (most likely first; use the other codes and readings if they point somewhere), ` +
    `**Check first** (2-3 short steps), **Can I keep driving?** (one line).`;

  let scheduled = false;
  ask(
    [
      { role: "system", content: systemPrompt(lang, mode) },
      { role: "user", content: question },
    ],
    {
      maxTokens: 320,
      onToken(text) {
        entry.text += text;
        if (!scheduled) {
          scheduled = true;
          requestAnimationFrame(() => {
            scheduled = false;
            refresh(drawer, key);
          });
        }
      },
      onDone(d) {
        entry.state = d.ok ? "done" : d.cancelled ? "stopped" : "error";
        entry.error = d.error;
        // Stopped before any words: go back to the "Ask" button.
        if (entry.state === "stopped" && !entry.text) answers.delete(key);
        refresh(drawer, key);
      },
    },
  );

  clearInterval(timer);
  timer = setInterval(() => {
    if (entry.state !== "running") return clearInterval(timer);
    if (!entry.text) refresh(drawer, key);
  }, 1000);
  refresh(drawer, key);
}

function bindButtons(drawer, args) {
  const section = drawer.querySelector(".ai-take");
  if (!section) return;
  section.__args = args;
  section.querySelector(".ai-take-ask")?.addEventListener("click", (e) => {
    e.stopPropagation();
    start(drawer, args);
  });
  section.querySelector(".ai-take-stop")?.addEventListener("click", (e) => {
    e.stopPropagation();
    cancel();
  });
}

export function bindAiTake(drawer, dtc, codes, lang, mode) {
  bindButtons(drawer, { dtc, codes, lang, mode });
}

const SPARK = `<svg class="ai-spark" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z"/></svg>`;
