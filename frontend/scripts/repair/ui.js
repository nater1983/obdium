// Repair Plan screen: a live diagnostic flow next to the ranked suspect
// parts. The mechanic answers one test at a time with a tap; the flow
// re-orders itself, the likelihood bars move, and the wrong-fix guard says
// whether a part is proven before it is bought.

import { buildPlan, rankTests, rankedParts, guard, verdict, forecast, autoAnswer, CONFIRM_AT } from "./engine.js";
import { LIVE, SYMPTOMS } from "./kb.js";
import { reviewPlan, nextChecks, stepHint } from "./ai.js";
import { rp } from "./strings.js";
import { onStatus, getStatus, refreshStatus, warmUp } from "../ai/client.js";
import { liveReadings, vehicleName } from "../ai/context.js";
import { getCurrentCodes, getExplainLanguage } from "../explain/panel.js";
import { LOCALES } from "../explain/engine.js";

const { emit, listen } = window.__TAURI__.event;

const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
  );
const pct = (p) => Math.round(p * 100);
const money = (c) => (c[1] ? `$${c[0]}–${c[1]}` : "");

const screen = document.getElementById("repair-plan");
const sidebarBtn = document.querySelector('.sidebar-button[data-screen="repair-plan"]');

// ---------------------------------------------------------------- state

const STORE = "obdium.repairPlans.v1";
const saved = (() => {
  try {
    return JSON.parse(localStorage.getItem(STORE)) || {};
  } catch {
    return {};
  }
})();

/** Codes typed by hand, and codes left out of the plan. */
let manualCodes = [];
const excluded = new Set();

let key = "";
let plan = null;
let state = null; // persisted per vehicle + code set
const ai = { review: null, checks: null, hints: {}, cancelReview: null };
const prevBars = new Map(); // part id -> last drawn probability (for animation)
let liveTimer = null;
let symOpen = false;
let prepOpen = false;

function freshState() {
  return { answers: {}, order: [], focus: null, planned: null, prep: [], verify: [], repaired: false, symptoms: [], ai: null, aiChecks: [] };
}

function persist() {
  if (!key || !state) return;
  saved[key] = { ...state, t: Date.now() };
  const keys = Object.keys(saved).sort((a, b) => (saved[b].t || 0) - (saved[a].t || 0));
  for (const k of keys.slice(12)) delete saved[k];
  try {
    localStorage.setItem(STORE, JSON.stringify(saved));
  } catch {}
}

function activeCodes() {
  const scanned = getCurrentCodes() || [];
  const all = [...scanned];
  for (const m of manualCodes) if (!all.some((c) => c.name === m.name)) all.push(m);
  return all;
}

function vehicleKey() {
  const vin = document.querySelector(".vin")?.textContent?.replace(/^VIN:\s*/i, "").trim() || "";
  return /\?/.test(vin) || !vin ? vehicleName() || "car" : vin;
}

/** Rebuild the plan when codes or symptoms change, keeping answers. */
function sync() {
  const codes = activeCodes();
  const used = codes.filter((c) => !excluded.has(c.name));
  const k = `${vehicleKey()}|${used.map((c) => c.name).sort().join(",")}`;
  if (k !== key) {
    key = k;
    state = { ...freshState(), ...(saved[k] || {}) };
    ai.review = state.ai || null;
    ai.checks = null;
    ai.hints = {};
    ai.cancelReview?.();
    ai.cancelReview = null;
  }
  plan = used.length ? buildPlan(used, state.symptoms) : null;
  // AI-suggested causes join the suspects with a small weight.
  if (plan && ai.review?.ok) {
    ai.review.extra.forEach((x, i) =>
      plan.parts.push({
        id: `ai:${i}`,
        kb: "ai",
        name: x.name,
        detail: x.why,
        cost: [0, 0],
        hours: 0,
        prior: 0.06,
        explains: [],
        ai: true,
      }),
    );
  }
  render();
  maybeReview();
}

function aiAdjust() {
  const m = {};
  if (!ai.review?.ok) return m;
  for (const [id, a] of Object.entries(ai.review.adjust)) m[id] = a.change === "more" ? 1.6 : 0.6;
  return m;
}

function extraTests() {
  return (state?.aiChecks || []).map((c, i) => ({
    id: `aiq${i}`,
    title: c.title,
    tool: rp("aiStep"),
    minutes: 10,
    how: [c.how].filter(Boolean),
    spec: c.expect,
    q: c.title + "?",
    yes: rp("yesFound"),
    no: rp("notIt"),
    live: null,
    lik: c.points_to ? { [c.points_to]: 0.85 } : {},
    base: c.points_to ? 0.08 : 0.3,
    ai: true,
  }));
}

// ---------------------------------------------------------------- actions

function answer(testId, value) {
  if (!state) return;
  if (value === null) {
    delete state.answers[testId];
    state.order = state.order.filter((x) => x !== testId);
    state.focus = testId;
  } else {
    state.answers[testId] = value;
    state.order = [...state.order.filter((x) => x !== testId), testId];
    state.focus = null;
  }
  if (state.planned && value) state.planned = state.planned; // keep plan
  persist();
  render();
}

function maybeReview(force = false) {
  if (!plan || (!force && ai.review) || ai.cancelReview) return;
  const st = getStatus();
  if (!force && st.state !== "ready") return;
  const lang = getExplainLanguage();
  const v = verdict(plan, state.answers, aiAdjust(), extraTests());
  const started = Date.now();
  ai.review = { status: "queued", started };
  const forKey = key;
  const cancel = reviewPlan(
    {
      plan,
      ranked: v.ranked.filter((r) => !r.part.ai),
      answers: state.answers,
      tests: [...plan.tests, ...extraTests()],
      codes: plan.codes,
      symptoms: state.symptoms.map((s) => SYMPTOMS[s]?.label).filter(Boolean),
      lang,
    },
    {
      onStart() {
        if (key !== forKey) return;
        ai.review = { status: "running", started: Date.now() };
        renderSide();
      },
      onDone(d) {
        ai.cancelReview = null;
        if (key !== forKey) return;
        if (d.ok) {
          d.extra = d.extra.map((x) => ({ ...x, name: tidy(x.name) }));
          ai.review = { status: "done", ...d };
          state.ai = ai.review;
          persist();
          sync();
        } else {
          ai.review = d.cancelled ? null : { status: "error", error: d.error };
          renderSide();
        }
      },
    },
  );
  // Keep the handle only while the request is still pending.
  if (ai.review?.status === "queued" || ai.review?.status === "running") ai.cancelReview = cancel;
  renderSide();
}

function tidy(name) {
  const s = String(name).replace(/_/g, " ").trim();
  return s.charAt(0).toUpperCase() + s.slice(1);
}

function askChecks() {
  if (!plan || ai.checks?.status === "running") return;
  const v = verdict(plan, state.answers, aiAdjust(), extraTests());
  const forKey = key;
  ai.checks = { status: "queued", started: Date.now() };
  nextChecks(
    {
      plan,
      ranked: v.ranked,
      answers: state.answers,
      tests: [...plan.tests, ...extraTests()],
      codes: plan.codes,
      symptoms: state.symptoms.map((s) => SYMPTOMS[s]?.label).filter(Boolean),
      lang: getExplainLanguage(),
    },
    {
      onStart() {
        if (key === forKey) ai.checks = { status: "running", started: Date.now() };
      },
      onDone(d) {
        if (key !== forKey) return;
        if (d.ok) {
          state.aiChecks = [...(state.aiChecks || []), ...d.checks];
          ai.checks = { status: "done" };
          persist();
        } else {
          ai.checks = { status: "error", error: d.error };
        }
        render();
      },
    },
  );
  render();
}

function askHint(test) {
  const h = ai.hints[test.id];
  if (h && (h.status === "running" || h.status === "queued")) return;
  const forKey = key;
  ai.hints[test.id] = { status: "queued", text: "", started: Date.now() };
  stepHint(
    { test, lang: getExplainLanguage() },
    {
      onStart() {
        if (ai.hints[test.id]) ai.hints[test.id] = { status: "running", text: "", started: Date.now() };
        if (key === forKey) renderHint(test.id);
      },
      onToken(text) {
        if (ai.hints[test.id]) ai.hints[test.id].text = text;
        if (key === forKey) renderHint(test.id);
      },
      onDone(d) {
        const cur = ai.hints[test.id];
        if (cur) cur.status = d.ok ? "done" : "error";
        if (cur && !d.ok) cur.error = d.cancelled ? rp("aiQueued") : d.error;
        if (key === forKey) renderHint(test.id);
      },
    },
  );
  renderHint(test.id);
}

// ---------------------------------------------------------------- render

function render() {
  if (!screen) return;
  const dir = LOCALES[getExplainLanguage()]?.meta?.dir || "ltr";
  screen.setAttribute("dir", dir);
  document.getElementById("rp-title").textContent = rp("title");
  document.getElementById("rp-sub").textContent = rp("sub");
  if (sidebarBtn) sidebarBtn.dataset.tooltip = rp("tip");
  const plannerBtn = document.getElementById("dtc-plan-button");
  if (plannerBtn) plannerBtn.querySelector("span").textContent = rp("title");
  renderContext();
  renderFlow();
  renderSide();
  scheduleLive();
}

function renderContext() {
  const el = document.getElementById("rp-context");
  const codes = activeCodes();
  const chips = codes
    .map(
      (c) => `
      <button type="button" class="rp-code ${excluded.has(c.name) ? "off" : ""}" data-code="${esc(c.name)}" title="${esc(c.description)}">
        <b>${esc(c.name)}</b><span>${esc(shortDesc(c.description))}</span>
      </button>`,
    )
    .join("");
  const symptoms = Object.entries(SYMPTOMS)
    .map(
      ([id, s]) =>
        `<button type="button" class="rp-sym ${state?.symptoms?.includes(id) ? "on" : ""}" data-sym="${id}">${esc(s.label)}</button>`,
    )
    .join("");
  el.innerHTML = `
    <div class="rp-ctx-row">
      <span class="rp-ctx-label">${esc(rp("codes"))}</span>
      <div class="rp-codes">${chips}</div>
      <form class="rp-add" id="rp-add">
        <input id="rp-add-input" maxlength="5" placeholder="P0171" aria-label="${esc(rp("addCode"))}" autocomplete="off" spellcheck="false" />
        <button type="submit" class="btn">${esc(rp("addCode"))}</button>
      </form>
    </div>
    ${
      plan
        ? `<details class="rp-ctx-row rp-sym-wrap" ${symOpen ? "open" : ""}>
             <summary><span class="rp-ctx-label">${esc(rp("symptoms"))}</span>
               <span class="rp-sym-sel">${
                 state.symptoms.length
                   ? state.symptoms.map((id) => `<span class="rp-sym on">${esc(SYMPTOMS[id]?.label)}</span>`).join("")
                   : `<span class="rp-muted">${esc(rp("symptomsHint"))}</span>`
               }</span><span class="rp-caret">▾</span></summary>
             <div class="rp-syms">${symptoms}</div>
           </details>`
        : ""
    }`;
  el.querySelector(".rp-sym-wrap")?.addEventListener("toggle", (e) => (symOpen = e.currentTarget.open));

  el.querySelectorAll(".rp-code").forEach((b) =>
    b.addEventListener("click", () => {
      const c = b.dataset.code;
      if (excluded.has(c)) excluded.delete(c);
      else if (manualCodes.some((m) => m.name === c) && !getCurrentCodes().some((x) => x.name === c)) {
        manualCodes = manualCodes.filter((m) => m.name !== c);
      } else excluded.add(c);
      sync();
    }),
  );
  el.querySelectorAll(".rp-sym").forEach((b) =>
    b.addEventListener("click", () => {
      const id = b.dataset.sym;
      state.symptoms = state.symptoms.includes(id) ? state.symptoms.filter((s) => s !== id) : [...state.symptoms, id];
      persist();
      sync();
    }),
  );
  el.querySelector("#rp-add").addEventListener("submit", (e) => {
    e.preventDefault();
    const input = el.querySelector("#rp-add-input");
    const code = input.value.trim().toUpperCase();
    if (!/^[PCBU][0-9A-F]{4}$/.test(code)) {
      input.classList.add("bad");
      setTimeout(() => input.classList.remove("bad"), 600);
      return;
    }
    input.value = "";
    if (activeCodes().some((c) => c.name === code)) return;
    manualCodes.push({ name: code, description: "", permanant: false, manual: true });
    emit("describe-dtcs", [code]);
    sync();
  });
}

function shortDesc(d) {
  const s = String(d || "").replace(/\s*\(.*?\)\s*/g, " ").trim();
  return s.length > 34 ? s.slice(0, 32) + "…" : s;
}

// ----- flow

function renderFlow() {
  const el = document.getElementById("rp-flow");
  if (!plan) {
    el.innerHTML = `
      <div class="rp-empty">
        <div class="rp-empty-icon">${ICON.clip}</div>
        <h3>${esc(rp("emptyTitle"))}</h3>
        <p>${esc(rp("emptyBody"))}</p>
        <button class="btn primary" id="rp-scan">${esc(rp("scan"))}</button>
      </div>`;
    el.querySelector("#rp-scan").addEventListener("click", () => emit("get-dtcs"));
    return;
  }

  const adj = aiAdjust();
  const extra = extraTests();
  const allTests = [...plan.tests, ...extra];

  // Answer automatic checks straight away.
  for (const t of allTests) {
    if (t.auto && !state.answers[t.id]) {
      const a = autoAnswer(t, plan);
      if (a) {
        state.answers[t.id] = a;
        state.order.push(t.id);
      }
    }
  }

  const v = verdict(plan, state.answers, adj, extra);
  const ranking = rankTests(plan, state.answers, adj, extra);
  const focus = (state.focus && ranking.find((r) => r.test.id === state.focus)) || ranking[0] || null;
  const upcoming = ranking.filter((r) => r !== focus);
  const best = ranking[0]?.score || 1;

  const nodes = [];
  let n = 0;

  if (plan.safety.length) {
    nodes.push(`<div class="rp-safety">${ICON.alert}<div><b>${esc(rp("safety"))}</b>${plan.safety.map((s) => `<p>${esc(s)}</p>`).join("")}</div></div>`);
  }

  // Prep checklist
  const prepDone = plan.prep.filter((_, i) => state.prep[i]).length;
  const volt = LIVE.batteryVoltage(liveReadings({ all: true }));
  nodes.push(`
    <details class="rp-node rp-prep ${prepDone === plan.prep.length ? "is-done" : ""}" ${prepOpen ? "open" : ""}>
      <summary><span class="rp-dot">${prepDone === plan.prep.length ? ICON.check : ICON.list}</span>
        <span class="rp-node-title">${esc(rp("prep"))}</span><span class="rp-count">${prepDone}/${plan.prep.length}</span>
        ${volt ? `<span class="rp-live-inline ${volt.verdict === "yes" ? "ok" : "warn"}" title="${esc(volt.note)}">${ICON.bolt}${esc(volt.values[0][1])}</span>` : ""}
        <span class="rp-caret">▾</span></summary>
      <div class="rp-prep-body">
        ${plan.prep.map((p, i) => `<label class="rp-check"><input type="checkbox" data-prep="${i}" ${state.prep[i] ? "checked" : ""}/><span>${esc(p)}</span></label>`).join("")}
        ${volt ? `<div class="rp-muted">${ICON.bolt} ${esc(volt.note)}</div>` : ""}
      </div>
    </details>`);

  // Done steps
  const answeredTests = state.order.map((id) => allTests.find((t) => t.id === id)).filter(Boolean);
  answeredTests.forEach((t, i) => {
    n++;
    const a = state.answers[t.id];
    const before = posteriorAt(i, answeredTests, adj, extra);
    const after = posteriorAt(i + 1, answeredTests, adj, extra);
    const moved = biggestMove(before, after);
    nodes.push(`
      <button type="button" class="rp-node rp-done a-${a}" data-reopen="${esc(t.id)}" title="${esc(rp("changeAnswer"))}">
        <span class="rp-dot">${a === "skip" ? ICON.skip : a === "yes" ? ICON.check : ICON.cross}</span>
        <span class="rp-done-main">
          <span class="rp-node-kicker">${esc(rp("step", { n }))}${t.ai ? ` · ${esc(rp("aiStep"))}` : ""}</span>
          <span class="rp-node-title">${esc(t.title)}</span>
        </span>
        <span class="rp-answer">${esc(a === "skip" ? rp("skipped") : a === "yes" ? t.yes : t.no)}</span>
        ${moved ? `<span class="rp-move ${moved.d > 0 ? "up" : "down"}">${moved.d > 0 ? "▲" : "▼"} ${esc(moved.name)} ${pct(moved.p)}%</span>` : ""}
      </button>`);
  });

  // Active step
  if (focus && !v.confirmed) {
    n++;
    nodes.push(activeHTML(focus, n, focus === ranking[0], v));
  } else if (focus && v.confirmed) {
    // Proven: show the remaining tests collapsed, the repair node below.
    upcoming.unshift(focus);
  }

  // AI: more checks when stuck
  const lowAfterWork = v.answered >= 3 && v.top && v.top.p < 0.5;
  if (!v.confirmed && (v.stuck || lowAfterWork || ai.checks)) {
    const st = ai.checks;
    const running = st && (st.status === "running" || st.status === "queued");
    nodes.push(`
      <div class="rp-node rp-ai-more ${running ? "is-running" : ""}">
        <span class="rp-dot">${ICON.spark}</span>
        ${
          running
            ? `<span class="rp-wait"><span class="ai-spinner"></span><span data-tick="${st.started}" data-tpl="aiChecksRunning"></span></span>`
            : `<button type="button" class="btn primary" id="rp-ask-checks" ${getStatus().state !== "ready" ? "disabled" : ""}>${ICON.spark}<span>${esc(rp("aiChecks"))}</span></button>
               ${st?.status === "error" ? `<span class="rp-error">${esc(rp("aiFailed", { e: st.error }))}</span>` : ""}`
        }
      </div>`);
  }

  // Upcoming
  if (upcoming.length && !v.confirmed) {
    nodes.push(`<div class="rp-upnext-label">${esc(rp("upcoming"))}</div>`);
    upcoming.forEach((r) => {
      n++;
      nodes.push(`
        <button type="button" class="rp-node rp-up" data-focus="${esc(r.test.id)}">
          <span class="rp-dot rp-num">${n}</span>
          <span class="rp-node-title">${esc(r.test.title)}${r.test.ai ? ` <em class="rp-ai-tag">${esc(rp("aiStep"))}</em>` : ""}</span>
          <span class="rp-up-meta">${esc(rp("minutes", { n: r.test.minutes }))}</span>
          <span class="rp-value" title="Information value"><i style="width:${Math.max(6, Math.round((r.score / best) * 100))}%"></i></span>
        </button>`);
    });
  }

  // Repair node
  const top = v.top;
  if (v.confirmed) {
    nodes.push(`
      <div class="rp-node rp-repair is-ready">
        <span class="rp-dot">${ICON.wrench}</span>
        <div class="rp-repair-main">
          <span class="rp-node-kicker">${esc(rp("repair"))}</span>
          <span class="rp-node-title">${esc(rp("repairReady", { part: top.part.name, p: pct(top.p) }))}</span>
          <span class="rp-repair-meta">${esc(money(top.part.cost))}${top.part.hours ? ` · ${top.part.hours} h` : ""} · ${esc(rp("confirmedBy", { t: top.proof.join(", ") }))}</span>
        </div>
        ${state.repaired ? `<span class="rp-answer ok">${ICON.check} ${esc(rp("repaired"))}</span>` : `<button type="button" class="btn primary" id="rp-repaired">${esc(rp("markRepaired"))}</button>`}
      </div>`);
  } else {
    nodes.push(`
      <div class="rp-node rp-repair is-locked">
        <span class="rp-dot">${ICON.lock}</span>
        <div class="rp-repair-main">
          <span class="rp-node-kicker">${esc(rp("repair"))}</span>
          <span class="rp-node-title">${esc(
            v.unproven
              ? rp("repairUnproven", { part: top.part.name, p: pct(top.p) })
              : rp("repairLocked", { t: pct(CONFIRM_AT), p: top ? pct(top.p) : 0, part: top?.part.name || "" }),
          )}</span>
        </div>
      </div>`);
  }

  // Verify node
  nodes.push(`
    <div class="rp-node rp-verify ${state.repaired ? "" : "is-locked"}">
      <span class="rp-dot">${ICON.shield}</span>
      <div class="rp-verify-main">
        <span class="rp-node-title">${esc(rp("verify"))}</span>
        ${plan.verify.map((s, i) => `<label class="rp-check"><input type="checkbox" data-verify="${i}" ${state.verify[i] ? "checked" : ""} ${state.repaired ? "" : "disabled"}/><span>${esc(s)}</span></label>`).join("")}
      </div>
    </div>`);

  el.innerHTML = `<div class="rp-rail">${nodes.join("")}</div>`;
  bindFlow(el, focus);
  tick();
}

/** Probabilities after the first `i` answered steps. */
function posteriorAt(i, answered, adj, extra) {
  const ans = {};
  answered.slice(0, i).forEach((t) => (ans[t.id] = state.answers[t.id]));
  return rankedParts(plan, ans, adj, extra);
}

function biggestMove(before, after) {
  let best = null;
  for (const a of after) {
    const b = before.find((x) => x.part.id === a.part.id);
    const d = a.p - (b?.p || 0);
    if (!best || Math.abs(d) > Math.abs(best.d)) best = { d, name: a.part.name, p: a.p };
  }
  return best && Math.abs(best.d) >= 0.05 ? best : null;
}

function activeHTML(r, n, recommended, v) {
  const t = r.test;
  // The two suspects this test separates best.
  const sep = v.ranked
    .slice(0, 6)
    .map((x) => ({ x, l: (t.lik[x.part.id] ?? t.lik[x.part.kb] ?? t.base) }))
    .sort((a, b) => b.x.p * Math.abs(b.l - t.base) - a.x.p * Math.abs(a.l - t.base));
  const a = sep[0]?.x.part.name;
  const b = sep.find((s) => Math.abs(s.l - (sep[0]?.l ?? 0)) > 0.3)?.x.part.name || sep[1]?.x.part.name;
  const fork = (list) =>
    list
      .slice(0, 3)
      .map((x) => `<li><span>${esc(x.part.name)}</span><b>${pct(x.p)}%</b></li>`)
      .join("");
  const ifYes = [...r.ifYes].sort((p, q) => q.p - p.p);
  const ifNo = [...r.ifNo].sort((p, q) => q.p - p.p);
  const hint = ai.hints[t.id];
  return `
    <section class="rp-node rp-active rp-enter" data-test="${esc(t.id)}">
      <span class="rp-dot rp-num pulse">${n}</span>
      <div class="rp-active-body">
        <div class="rp-active-head">
          <span class="rp-tag ${recommended ? "rec" : ""}">${esc(recommended ? rp("next") : rp("chosen"))}</span>
          ${t.ai ? `<span class="rp-tag ai">${ICON.spark}${esc(rp("aiStep"))}</span>` : ""}
          <span class="rp-meta">${ICON.tool}${esc(t.tool)} · ${esc(rp("minutes", { n: t.minutes }))}${t.forCode ? ` · ${esc(rp("forCode", { code: t.forCode }))}` : ""}</span>
        </div>
        <h3>${esc(t.title)}</h3>
        ${a && b && a !== b ? `<p class="rp-why">${esc(rp("why", { a, b }))}</p>` : ""}
        <ol class="rp-how">${t.how.map((h) => `<li>${esc(h)}</li>`).join("")}</ol>
        ${t.spec ? `<div class="rp-spec"><b>${esc(rp("spec"))}</b>${esc(t.spec)}</div>` : ""}
        ${t.live ? `<div class="rp-live" id="rp-live" data-live="${esc(t.live)}"></div>` : ""}
        <div class="rp-question">${esc(t.q)}</div>
        <div class="rp-answers">
          <button type="button" class="rp-ans yes" data-answer="yes">${esc(t.yes)}</button>
          <button type="button" class="rp-ans no" data-answer="no">${esc(t.no)}</button>
          <button type="button" class="rp-ans skip" data-answer="skip">${esc(rp("skip"))}</button>
        </div>
        <div class="rp-fork">
          <svg class="rp-fork-lines" viewBox="0 0 200 24" preserveAspectRatio="none" aria-hidden="true">
            <path d="M100 0 C100 14, 50 10, 50 24" /><path d="M100 0 C100 14, 150 10, 150 24" />
          </svg>
          <div class="rp-branch yes"><div class="rp-branch-h">${esc(rp("ifAnswer", { a: t.yes }))} <i>${pct(r.pYes)}%</i></div><ul>${fork(ifYes)}</ul></div>
          <div class="rp-branch no"><div class="rp-branch-h">${esc(rp("ifAnswer", { a: t.no }))} <i>${pct(1 - r.pYes)}%</i></div><ul>${fork(ifNo)}</ul></div>
        </div>
        <div class="rp-hint" id="rp-hint-${esc(t.id)}">${hintHTML(t, hint)}</div>
      </div>
    </section>`;
}

function hintHTML(t, h) {
  const ready = getStatus().state === "ready";
  if (!h) {
    return `<button type="button" class="btn rp-hint-btn" data-hint="${esc(t.id)}" ${ready ? "" : "disabled"}>${ICON.spark}<span>${esc(rp("hint"))}</span></button>`;
  }
  if ((h.status === "running" || h.status === "queued") && !h.text) {
    return `<span class="rp-wait"><span class="ai-spinner"></span><span data-tick="${h.started}" data-tpl="${h.status === "queued" ? "aiQueued" : "hintRunning"}"></span></span>`;
  }
  if (h.status === "error") {
    return `<span class="rp-error">${esc(rp("aiFailed", { e: h.error || "?" }))}</span> <button type="button" class="btn rp-hint-btn" data-hint="${esc(t.id)}">${esc(rp("aiRetry"))}</button>`;
  }
  return `<div class="rp-hint-text">${ICON.spark}<p>${esc(h.text)}${h.status === "running" ? '<span class="ai-caret"></span>' : ""}</p></div>`;
}

function renderHint(testId) {
  const el = document.getElementById(`rp-hint-${testId}`);
  if (!el) return;
  const t = [...plan.tests, ...extraTests()].find((x) => x.id === testId);
  if (!t) return;
  el.innerHTML = hintHTML(t, ai.hints[testId]);
  el.querySelector("[data-hint]")?.addEventListener("click", () => askHint(t));
  tick();
}

function bindFlow(el, focus) {
  el.querySelectorAll("[data-answer]").forEach((b) =>
    b.addEventListener("click", () => {
      const node = b.closest("[data-test]");
      node.classList.add("rp-leave");
      setTimeout(() => answer(node.dataset.test, b.dataset.answer), 160);
    }),
  );
  el.querySelectorAll("[data-reopen]").forEach((b) => b.addEventListener("click", () => answer(b.dataset.reopen, null)));
  el.querySelectorAll("[data-focus]").forEach((b) =>
    b.addEventListener("click", () => {
      state.focus = b.dataset.focus;
      persist();
      renderFlow();
      el.querySelector(".rp-active")?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }),
  );
  el.querySelector(".rp-prep")?.addEventListener("toggle", (e) => (prepOpen = e.currentTarget.open));
  el.querySelectorAll("[data-prep]").forEach((c) =>
    c.addEventListener("change", () => {
      state.prep[+c.dataset.prep] = c.checked;
      persist();
      const done = plan.prep.filter((_, i) => state.prep[i]).length;
      el.querySelector(".rp-prep .rp-count").textContent = `${done}/${plan.prep.length}`;
      el.querySelector(".rp-prep").classList.toggle("is-done", done === plan.prep.length);
    }),
  );
  el.querySelectorAll("[data-verify]").forEach((c) =>
    c.addEventListener("change", () => {
      state.verify[+c.dataset.verify] = c.checked;
      persist();
    }),
  );
  el.querySelector("#rp-repaired")?.addEventListener("click", () => {
    state.repaired = true;
    persist();
    renderFlow();
  });
  el.querySelector("#rp-ask-checks")?.addEventListener("click", askChecks);
  if (focus) el.querySelector(`[data-hint="${CSS.escape(focus.test.id)}"]`)?.addEventListener("click", () => askHint(focus.test));
}

// ----- side panel

function renderSide() {
  const el = document.getElementById("rp-side");
  if (!plan) {
    el.innerHTML = "";
    return;
  }
  const adj = aiAdjust();
  const extra = extraTests();
  const v = verdict(plan, state.answers, adj, extra);
  const top = v.top;
  const g = state.planned ? guard(plan, state.answers, adj, state.planned, extra) : null;
  const plannedPart = state.planned && v.ranked.find((r) => r.part.id === state.planned);

  const circ = 2 * Math.PI * 42;
  const topP = top ? top.p : 0;
  const prevTop = prevBars.get("__top") ?? 0;

  el.innerHTML = `
    <div class="rp-card rp-conf ${v.confirmed ? "is-ok" : ""}">
      <svg viewBox="0 0 100 100" class="rp-donut" aria-hidden="true">
        <circle cx="50" cy="50" r="42" class="track"/>
        <circle cx="50" cy="50" r="42" class="arc" transform="rotate(-90 50 50)" style="stroke-dasharray:${circ};stroke-dashoffset:${circ * (1 - prevTop)}"/>
        <line x1="50" y1="2" x2="50" y2="15" class="mark" transform="rotate(${CONFIRM_AT * 360} 50 50)"/>
        <text x="50" y="57" class="pct">${pct(topP)}%</text>
      </svg>
      <div class="rp-conf-text">
        <span class="rp-node-kicker">${esc(rp("confidence"))}</span>
        <b>${esc(top?.part.name || "")}</b>
        <span class="rp-muted">${esc(rp("mostLikely"))} · ${v.answered} ${esc(rp("done").toLowerCase())}</span>
      </div>
    </div>

    ${g && plannedPart ? guardHTML(g, plannedPart) : ""}

    ${aiCardHTML()}

    <div class="rp-card rp-parts">
      <div class="rp-card-h">${esc(rp("suspects"))}</div>
      ${v.ranked.slice(0, 8).map((r, i) => partHTML(r, i)).join("")}
    </div>

    ${plan.warnings.length ? `<div class="rp-card rp-warn"><div class="rp-card-h">${ICON.alert}${esc(rp("avoid"))}</div><ul>${plan.warnings.map((w) => `<li>${esc(w)}</li>`).join("")}</ul></div>` : ""}

    <div class="rp-side-actions">
      <button type="button" class="btn" id="rp-copy">${esc(rp("copy"))}</button>
      <button type="button" class="btn" id="rp-reset">${esc(rp("reset"))}</button>
    </div>
    <p class="rp-disclaimer">${esc(rp("disclaimer"))}</p>`;

  // Animate from the last drawn values to the new ones.
  requestAnimationFrame(() => {
    el.querySelector(".rp-donut .arc")?.style.setProperty("stroke-dashoffset", String(circ * (1 - topP)));
    el.querySelectorAll(".rp-bar i[data-p]").forEach((i) => (i.style.width = `${i.dataset.p}%`));
    prevBars.set("__top", topP);
    v.ranked.forEach((r) => prevBars.set(r.part.id, r.p));
  });

  el.querySelectorAll("[data-plan]").forEach((b) =>
    b.addEventListener("click", () => {
      state.planned = state.planned === b.dataset.plan ? null : b.dataset.plan;
      persist();
      renderSide();
    }),
  );
  el.querySelector("[data-goto]")?.addEventListener("click", (e) => {
    state.focus = e.currentTarget.dataset.goto;
    persist();
    renderFlow();
    document.querySelector("#rp-flow .rp-active")?.scrollIntoView({ block: "start", behavior: "smooth" });
  });
  el.querySelector("#rp-ai-run")?.addEventListener("click", () => {
    ai.review = null;
    state.ai = null;
    refreshStatus(true);
    maybeReview(true);
  });
  el.querySelector("#rp-copy").addEventListener("click", (e) => copyJobSheet(e.currentTarget, v));
  el.querySelector("#rp-reset").addEventListener("click", () => {
    if (!confirm(rp("resetConfirm"))) return;
    const symptoms = state.symptoms;
    state = { ...freshState(), symptoms };
    ai.review = null;
    ai.checks = null;
    ai.hints = {};
    persist();
    sync();
  });
  tick();
}

function partHTML(r, i) {
  const p = r.part;
  const a = ai.review?.ok ? ai.review.adjust[p.id] : null;
  const prev = prevBars.has(p.id) ? prevBars.get(p.id) : 0;
  const planned = state.planned === p.id;
  return `
    <div class="rp-part ${planned ? "is-planned" : ""} ${p.ai ? "is-ai" : ""} ${i === 0 ? "is-top" : ""}">
      <div class="rp-part-row">
        <span class="rp-part-name">${esc(p.name)}</span>
        <span class="rp-part-p">${pct(r.p)}%</span>
      </div>
      <div class="rp-bar"><i data-p="${(r.p * 100).toFixed(1)}" style="width:${(prev * 100).toFixed(1)}%"></i><s style="left:${pct(CONFIRM_AT)}%"></s></div>
      <div class="rp-part-meta">
        ${p.cost[1] ? `<span>${esc(money(p.cost))}</span>` : ""}
        ${p.hours ? `<span>${p.hours} h</span>` : ""}
        ${p.explains.length > 1 ? `<span class="rp-chip">${esc(rp("explains", { codes: p.explains.join(" + ") }))}</span>` : ""}
        ${a ? `<span class="rp-chip ai ${a.change}" title="${esc(a.why)}">${ICON.spark}${esc(rp(a.change === "more" ? "aiMore" : "aiLess"))}</span>` : ""}
        ${p.ai ? `<span class="rp-chip ai">${ICON.spark}${esc(rp("aiSuggested"))}</span>` : ""}
      </div>
      ${a?.why ? `<div class="rp-part-why">${esc(a.why)}</div>` : p.detail ? `<div class="rp-part-why">${esc(p.detail)}</div>` : ""}
      ${r.support.length ? `<div class="rp-ev ok">${ICON.check}${esc(r.support.join(" · "))}</div>` : ""}
      ${r.against.length ? `<div class="rp-ev bad">${ICON.cross}${esc(r.against.join(" · "))}</div>` : ""}
      <button type="button" class="rp-plan-btn ${planned ? "on" : ""}" data-plan="${esc(p.id)}">${esc(planned ? rp("planned") : rp("planReplace"))}</button>
    </div>`;
}

function guardHTML(g, r) {
  const name = r.part.name;
  let body;
  if (g.level === "go") body = `<b>${esc(rp("guardGo", { part: name, p: pct(g.p) }))}</b>`;
  else if (g.level === "stop")
    body = `<b>${esc(rp("guardStop", { part: name, p: pct(g.p), top: g.top.part.name, tp: pct(g.top.p) }))}</b>`;
  else body = `<b>${esc(rp("guardWait", { part: name, p: pct(g.p), risk: g.risk }))}</b>`;
  const test = g.level !== "go" && g.test;
  return `
    <div class="rp-card rp-guard g-${g.level}">
      <span class="rp-guard-icon">${g.level === "go" ? ICON.check : g.level === "stop" ? ICON.stop : ICON.alert}</span>
      <div>
        ${body}
        ${test ? `<p>${esc(rp(g.level === "stop" ? "guardStopTest" : "guardWaitTest", { test: test.title, m: test.minutes }))}</p><button type="button" class="btn" data-goto="${esc(test.id)}">${esc(rp("goTest"))}</button>` : ""}
      </div>
    </div>`;
}

function aiCardHTML() {
  const st = getStatus();
  const r = ai.review;
  let body;
  if (r?.status === "running" || r?.status === "queued") {
    body = `<span class="rp-wait"><span class="ai-spinner"></span><span data-tick="${r.started}" data-tpl="${r.status === "queued" ? "aiQueued" : "aiReviewing"}"></span></span>`;
  } else if (r?.ok) {
    const changed = Object.keys(r.adjust).length + r.extra.length;
    body = `
      <span class="rp-muted">${esc(rp(changed ? "aiDone" : "aiNoChange", { s: Math.round(r.seconds || 0) }))}</span>
      ${r.tip ? `<p class="rp-ai-tip">${esc(r.tip)}</p>` : ""}
      <button type="button" class="btn rp-small" id="rp-ai-run">${esc(rp("aiRetry"))}</button>`;
  } else if (r?.status === "error") {
    body = `<span class="rp-error">${esc(rp("aiFailed", { e: r.error || "?" }))}</span> <button type="button" class="btn rp-small" id="rp-ai-run">${esc(rp("aiRetry"))}</button>`;
  } else if (st.state === "ready" || st.state === "unknown" || st.state === "starting") {
    body = `<button type="button" class="btn rp-small" id="rp-ai-run">${ICON.spark}<span>${esc(rp("aiRun"))}</span></button>`;
  } else {
    body = `<span class="rp-muted">${esc(rp("aiOff"))}</span>`;
  }
  return `<div class="rp-card rp-ai"><div class="rp-card-h">${ICON.spark}${esc(rp("aiReview"))}</div>${body}</div>`;
}

// ----- live data & timers

function renderLive() {
  const box = document.getElementById("rp-live");
  if (!box) return;
  const fn = LIVE[box.dataset.live];
  const res = fn ? fn(liveReadings({ all: true })) : null;
  if (!res) {
    box.innerHTML = `<div class="rp-live-h">${ICON.pulse}${esc(rp("live"))}</div><p class="rp-muted">${esc(rp("liveNone"))}</p>`;
    return;
  }
  const t = [...plan.tests, ...extraTests()].find((x) => x.id === box.closest("[data-test]")?.dataset.test);
  box.innerHTML = `
    <div class="rp-live-h">${ICON.pulse}${esc(rp("live"))}</div>
    <div class="rp-live-vals">${res.values.map(([k, v]) => `<div><span>${esc(k)}</span><b>${esc(v)}</b></div>`).join("")}</div>
    <p class="rp-muted">${esc(res.note)}</p>
    ${res.verdict && t ? `<div class="rp-live-suggest">${esc(rp("liveSuggests", { a: res.verdict === "yes" ? t.yes : t.no }))}</div>` : ""}`;
  document.querySelectorAll(".rp-ans").forEach((b) => b.classList.toggle("suggested", b.dataset.answer === res.verdict));
}

function scheduleLive() {
  clearInterval(liveTimer);
  renderLive();
  liveTimer = setInterval(() => {
    if (screen.style.display === "none") return;
    renderLive();
    tick();
  }, 1000);
}

/** Update every "… {s} s" counter in place. */
function tick() {
  screen.querySelectorAll("[data-tick]").forEach((el) => {
    const s = Math.round((Date.now() - Number(el.dataset.tick)) / 1000);
    el.textContent = rp(el.dataset.tpl, { s });
  });
}

// ----- job sheet

function copyJobSheet(btn, v) {
  const allTests = [...plan.tests, ...extraTests()];
  const lines = [];
  lines.push(`REPAIR JOB SHEET · ${new Date().toLocaleString()}`);
  lines.push(`Vehicle: ${vehicleName() || "unknown"}  ${vehicleKey() !== vehicleName() ? `VIN ${vehicleKey()}` : ""}`.trim());
  lines.push(`Codes: ${plan.codes.map((c) => `${c.name} ${c.description || ""}`.trim()).join("; ")}`);
  if (state.symptoms.length) lines.push(`Symptoms: ${state.symptoms.map((s) => SYMPTOMS[s]?.label).join(", ")}`);
  lines.push("");
  lines.push("Tests performed:");
  state.order.forEach((id, i) => {
    const t = allTests.find((x) => x.id === id);
    if (!t) return;
    const a = state.answers[id];
    lines.push(`  ${i + 1}. ${t.title}: ${a === "skip" ? "skipped" : a === "yes" ? t.yes : t.no}`);
  });
  if (!state.order.length) lines.push("  (none yet)");
  lines.push("");
  lines.push("Likely causes:");
  v.ranked.slice(0, 5).forEach((r) => lines.push(`  ${pct(r.p)}%  ${r.part.name}${r.part.cost[1] ? `  (${money(r.part.cost)})` : ""}`));
  lines.push("");
  lines.push(v.confirmed ? `Repair: ${v.top.part.name}${state.repaired ? " (done)" : ""}` : "Repair: not proven yet, further testing required.");
  if (state.repaired) plan.verify.forEach((s, i) => lines.push(`  [${state.verify[i] ? "x" : " "}] ${s}`));
  if (ai.review?.ok && ai.review.tip) lines.push("", `AI note: ${ai.review.tip}`);
  navigator.clipboard?.writeText(lines.join("\n")).then(() => {
    btn.textContent = rp("copied");
    setTimeout(() => (btn.textContent = rp("copy")), 1400);
  });
}

// ---------------------------------------------------------------- wiring

listen("dtc-descriptions", (e) => {
  for (const d of e.payload || []) {
    const m = manualCodes.find((c) => c.name === d.name);
    if (m && d.description && d.description !== "none") m.description = d.description;
  }
  key = ""; // descriptions change the families: rebuild
  sync();
});

window.addEventListener("obdium-codes", () => sync());
window.addEventListener("obdium-language", () => {
  if (plan) render();
});

onStatus((st) => {
  if (screen.style.display === "none") return;
  if (st.state === "ready" && plan && !ai.review) maybeReview();
  else renderSide();
});

sidebarBtn?.addEventListener("click", () => {
  refreshStatus(true);
  const st = getStatus();
  if (st.state !== "ready" || !st.loaded) warmUp();
  sync();
});

/** Open the planner (from the trouble-code screen or drawer). */
export function openPlanner(code) {
  if (code) excluded.clear();
  sidebarBtn?.click();
}
window.openRepairPlanner = openPlanner;

document.getElementById("dtc-plan-button")?.addEventListener("click", () => openPlanner());

const ICON = {
  check: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>`,
  cross: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg>`,
  skip: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m5 4 10 8-10 8z"/><path d="M19 5v14"/></svg>`,
  list: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01"/></svg>`,
  lock: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="11" width="16" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>`,
  wrench: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>`,
  shield: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>`,
  alert: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4M12 17h.01"/></svg>`,
  stop: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="m5.7 5.7 12.6 12.6"/></svg>`,
  spark: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m12 3-1.9 5.8a2 2 0 0 1-1.3 1.3L3 12l5.8 1.9a2 2 0 0 1 1.3 1.3L12 21l1.9-5.8a2 2 0 0 1 1.3-1.3L21 12l-5.8-1.9a2 2 0 0 1-1.3-1.3Z"/></svg>`,
  tool: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.7 6.3a1 1 0 0 0 0 1.4l1.6 1.6a1 1 0 0 0 1.4 0l3.77-3.77a6 6 0 0 1-7.94 7.94l-6.91 6.91a2.12 2.12 0 0 1-3-3l6.91-6.91a6 6 0 0 1 7.94-7.94l-3.76 3.76z"/></svg>`,
  bolt: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 3 14h9l-1 8 10-12h-9z"/></svg>`,
  pulse: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 12h-4l-3 9L9 3l-3 9H2"/></svg>`,
  clip: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="m9 14 2 2 4-4"/></svg>`,
};

sync();
