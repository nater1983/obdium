// Repair planning engine.
//
// A plan is built from the codes (and optional symptoms): the matching code
// families give a weighted list of suspect parts and a pool of tests. Every
// answer updates the part probabilities with Bayes' rule, and the next test
// is the one that is expected to tell the suspects apart best per minute of
// work. The same numbers drive the "wrong-fix guard": before a part is
// bought, the plan says how likely it is to fix the fault and which test
// would settle it.

import { classify, LOCALES } from "../explain/engine.js";
import { PARTS, TESTS, FAMILIES, CIRCUIT_FAMILY, SYMPTOMS, PREP, VERIFY_GENERIC, SAFETY } from "./kb.js";

export const CONFIRM_AT = 0.75; // probability at which a part counts as confirmed
const MAX_TESTS = 9;

const fmt = (s, v) => String(s).replace(/\{(\w+)\}/g, (_, k) => (v[k] ?? ""));

function componentName(component) {
  return LOCALES.en.components?.[component]?.name || "related";
}

/** "Engine Coolant Temperature Circuit High" -> "Engine Coolant Temperature sensor". */
function partFromDescription(desc, component) {
  const d = String(desc || "").replace(/\s*\(.*?\)\s*/g, " ").trim();
  if (!d || /^none$/i.test(d)) return `${componentName(component)} sensor / actuator`;
  const m = d.match(/^(.*?\b(sensor|solenoid|valve|switch|motor|relay|actuator|module|heater|injector|coil|pump|lamp))\b/i);
  if (m) return m[1].trim();
  const head = d.split(/\s+(circuit|range|performance|malfunction|low|high|input|signal)\b/i)[0].trim();
  return `${head} sensor / actuator`;
}

/** Which family a code belongs to. */
export function familyFor(dtc) {
  const info = { ...classify(dtc.name, dtc.description), description: dtc.description };
  const fam = FAMILIES.find((f) => f.match(String(dtc.name || "").toUpperCase(), info)) || null;
  return { family: fam || CIRCUIT_FAMILY, info, fallback: !fam };
}

/**
 * Build a fresh plan.
 * @param {Array<{name, description, permanant?}>} codes
 * @param {string[]} symptoms ids from SYMPTOMS
 */
export function buildPlan(codes, symptoms = []) {
  const entries = codes.map((dtc) => ({ dtc, ...familyFor(dtc) }));

  // ----- suspects: merge each family's (normalised) weights
  const parts = new Map();
  for (const e of entries) {
    const comp = componentName(e.info.component);
    const total = Object.values(e.family.parts).reduce((a, b) => a + b, 0);
    for (const [id, w] of Object.entries(e.family.parts)) {
      const base = PARTS[id];
      if (!base) continue;
      // Generic parts ("the sensor", "wiring") are per component.
      const key = id === "sensor" || (id === "wiring" && e.fallback) ? `${id}:${e.info.component}` : id;
      const p = parts.get(key) || {
        id: key,
        kb: id,
        name: id === "sensor" ? partFromDescription(e.dtc.description, e.info.component) : fmt(base.name, { component: comp.toLowerCase() }),
        detail: base.detail || "",
        cost: base.cost,
        hours: base.hours,
        prior: 0,
        explains: new Set(),
      };
      p.prior += w / total;
      p.explains.add(e.dtc.name);
      parts.set(key, p);
    }
  }
  // A part that explains several codes at once is a stronger suspect.
  for (const p of parts.values()) {
    p.prior *= 1 + 0.6 * (p.explains.size - 1);
    for (const s of symptoms) p.prior *= SYMPTOMS[s]?.boost?.[p.kb] ?? 1;
    p.explains = [...p.explains];
  }

  // ----- tests: union in family order, interleaved so every code gets coverage
  const tests = [];
  const seen = new Set();
  const lists = entries.map((e) => e.family.tests.map((t) => ({ t, e })));
  for (let i = 0; tests.length < MAX_TESTS * 2 && lists.some((l) => l[i]); i++) {
    for (const l of lists) {
      const item = l[i];
      if (!item || seen.has(item.t) || !TESTS[item.t]) continue;
      seen.add(item.t);
      tests.push(makeTest(item.t, item.e));
    }
  }

  const prep = [...PREP, ...new Set(entries.flatMap((e) => e.family.prep || []))];
  const warnings = [...new Set(entries.flatMap((e) => e.family.warnings || []))];
  const safety = [...new Set(entries.map((e) => SAFETY[e.info.component]).filter(Boolean))];
  const verify = [...new Set([...entries.flatMap((e) => e.family.verify || []), ...VERIFY_GENERIC])];

  return {
    codes: codes.map((c) => ({ name: c.name, description: c.description })),
    families: entries.map((e) => ({ code: e.dtc.name, id: e.family.id, label: e.family.label, component: e.info.component, severity: e.info.severity })),
    symptoms: [...symptoms],
    parts: [...parts.values()],
    tests: tests.slice(0, MAX_TESTS + 3),
    prep,
    warnings,
    safety,
    verify,
  };
}

function makeTest(id, entry) {
  const t = TESTS[id];
  const comp = componentName(entry.info.component).toLowerCase();
  const cyl = entry.info.cylinder ? ` (cylinder ${entry.info.cylinder})` : "";
  // Generic part ids in this test map to this code's component.
  const lik = {};
  for (const [k, v] of Object.entries(t.lik)) {
    lik[k] = v;
    if ((k === "sensor" || k === "wiring") && entry.fallback) lik[`${k}:${entry.info.component}`] = v;
  }
  return {
    id,
    title: fmt(t.title, { component: comp, cyl }),
    tool: t.tool,
    minutes: t.minutes,
    how: t.how,
    spec: t.spec || "",
    q: t.q,
    yes: t.yes,
    no: t.no,
    live: t.live || null,
    auto: t.auto || null,
    lik,
    base: t.base ?? 0.1,
    forCode: entry.dtc.name,
  };
}

// ---------------------------------------------------------------- probabilities

function likelihood(test, part) {
  if (test.lik[part.id] != null) return test.lik[part.id];
  if (test.lik[part.kb] != null && !part.id.includes(":")) return test.lik[part.kb];
  return test.base;
}

/**
 * Probabilities for every part given the answers so far.
 * @param plan
 * @param {Record<string, "yes"|"no"|"skip">} answers by test id
 * @param {Record<string, number>} aiAdjust multiplier per part id
 */
export function posterior(plan, answers = {}, aiAdjust = {}, extraTests = []) {
  const all = [...plan.tests, ...extraTests];
  const w = plan.parts.map((p) => {
    let x = Math.max(p.prior, 1e-4) * (aiAdjust[p.id] ?? 1);
    for (const t of all) {
      const a = answers[t.id];
      if (a !== "yes" && a !== "no") continue;
      const l = likelihood(t, p);
      x *= a === "yes" ? l : 1 - l;
    }
    return x;
  });
  const sum = w.reduce((a, b) => a + b, 0) || 1;
  return plan.parts.map((p, i) => ({ part: p, p: w[i] / sum }));
}

const entropy = (ps) => -ps.reduce((a, p) => (p > 0 ? a + p * Math.log2(p) : a), 0);

/** Expected probabilities after each answer + the information the test gives. */
export function forecast(plan, answers, aiAdjust, test, extraTests = []) {
  const now = posterior(plan, answers, aiAdjust, extraTests);
  const pYes = now.reduce((a, x) => a + x.p * likelihood(test, x.part), 0);
  const ifYes = posterior(plan, { ...answers, [test.id]: "yes" }, aiAdjust, extraTests);
  const ifNo = posterior(plan, { ...answers, [test.id]: "no" }, aiAdjust, extraTests);
  const h0 = entropy(now.map((x) => x.p));
  const h1 = pYes * entropy(ifYes.map((x) => x.p)) + (1 - pYes) * entropy(ifNo.map((x) => x.p));
  return { pYes, ifYes, ifNo, gain: Math.max(0, h0 - h1) };
}

/** Open tests ranked by information per minute (best first). */
export function rankTests(plan, answers, aiAdjust, extraTests = []) {
  const open = [...plan.tests, ...extraTests].filter((t) => !answers[t.id]);
  return open
    .map((t) => {
      // Automatic checks (from the code list) cost nothing: do them first.
      const f = forecast(plan, answers, aiAdjust, t, extraTests);
      const score = t.auto ? 99 : f.gain / (1 + t.minutes / 15);
      return { test: t, score, ...f };
    })
    .sort((a, b) => b.score - a.score);
}

/** Answer that can be decided without the mechanic (from the code list). */
export function autoAnswer(test, plan) {
  if (test.auto === "engineCodes") {
    const other = plan.families.some((f) => ["lean", "rich", "misfire_cyl", "misfire_random", "o2_circuit"].includes(f.id));
    return other ? "yes" : "no";
  }
  return null;
}

/** Most likely parts first, with the evidence behind each. */
export function rankedParts(plan, answers, aiAdjust, extraTests = []) {
  const post = posterior(plan, answers, aiAdjust, extraTests);
  const all = [...plan.tests, ...extraTests];
  return post
    .map((x) => {
      const support = [];
      const against = [];
      const proof = [];
      for (const t of all) {
        const a = answers[t.id];
        if (a !== "yes" && a !== "no") continue;
        const l = likelihood(t, x.part);
        const effect = a === "yes" ? l / Math.max(t.base, 0.02) : (1 - l) / Math.max(1 - t.base, 0.02);
        if (effect >= 2) support.push(t.title);
        else if (effect <= 0.4) against.push(t.title);
        // Direct proof: a test that is usually positive for this part and
        // rarely for anything else (smoke test found the leak, misfire
        // moved with the coil). Symptoms, AI hints and indirect tests can
        // rank a part first, but never prove it.
        if (a === "yes" && l >= 0.75 && t.base <= 0.15) proof.push(t.title);
      }
      return { ...x, support, against, proof };
    })
    .sort((a, b) => b.p - a.p);
}

/**
 * Wrong-fix guard for a part the mechanic plans to replace.
 * @returns {{level: "go"|"wait"|"stop", p, risk, test?: object, reason}}
 */
export function guard(plan, answers, aiAdjust, partId, extraTests = []) {
  const ranked = rankedParts(plan, answers, aiAdjust, extraTests);
  const r = ranked.find((x) => x.part.id === partId);
  if (!r) return null;
  const mid = (r.part.cost[0] + r.part.cost[1]) / 2;
  const risk = Math.round((mid * (1 - r.p)) / 10) * 10;

  // The open test that best separates this part from the rest.
  const open = [...plan.tests, ...extraTests].filter((t) => !answers[t.id]);
  let best = null;
  for (const t of open) {
    const lp = likelihood(t, r.part);
    const others = ranked.filter((x) => x.part.id !== partId);
    const sumO = others.reduce((a, x) => a + x.p, 0) || 1;
    const lo = others.reduce((a, x) => a + x.p * likelihood(t, x.part), 0) / sumO;
    const sep = Math.abs(lp - lo) / (1 + t.minutes / 20);
    if (!best || sep > best.sep) best = { t, sep };
  }

  if (r.p >= CONFIRM_AT && r.proof.length) {
    return { level: "go", p: r.p, risk, reason: r.proof };
  }
  if (r.p < 0.05 || (r.p < 0.1 && r.against.length)) {
    return { level: "stop", p: r.p, risk, reason: r.against, test: best?.t || null, top: ranked[0] };
  }
  return { level: "wait", p: r.p, risk, reason: r.support, test: best && best.sep > 0.05 ? best.t : null, top: ranked[0] };
}

/** Is the plan at the point where a repair is justified? */
export function verdict(plan, answers, aiAdjust, extraTests = []) {
  const ranked = rankedParts(plan, answers, aiAdjust, extraTests);
  const top = ranked[0];
  const answered = Object.values(answers).filter((a) => a === "yes" || a === "no").length;
  const open = [...plan.tests, ...extraTests].filter((t) => !answers[t.id]).length;
  return {
    top,
    ranked,
    answered,
    open,
    confirmed: Boolean(top && top.p >= CONFIRM_AT && top.proof.length),
    // Likely but not proven by a direct test yet.
    unproven: Boolean(top && top.p >= CONFIRM_AT && !top.proof.length),
    stuck: open === 0 && !(top && top.p >= CONFIRM_AT && top.proof.length),
  };
}
