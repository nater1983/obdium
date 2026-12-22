// The AI's jobs in the repair planner. None of them needs typing:
//
//  1. reviewPlan  – once per plan, in the background: adjusts the suspects
//                   for this exact car (known pattern failures, the live
//                   readings) and may name causes the rule base missed.
//  2. nextChecks  – when the tests run out without a clear answer: suggests
//                   up to three more checks, which join the flow as steps.
//  3. stepHint    – one tap on a step: where the part is on this car and
//                   any car-specific trick for doing the test.
//
// 1 and 2 use structured JSON output (Ollama `format`), so the answer can be
// merged into the plan instead of being shown as a wall of text.
// The model runs one request at a time; requests here are queued so they
// don't cancel each other.

import { ask } from "../ai/client.js";
import { carContext, languageName, vehicleName } from "../ai/context.js";

const SYSTEM = (lang) =>
  [
    "You are the diagnostic assistant inside OBDium, working next to a professional mechanic at the car.",
    "You review a repair plan built from the car's OBD-II data.",
    "Use known failure patterns for the exact vehicle when you know them. Never invent readings or codes.",
    "If you are not sure about something specific to this vehicle, say nothing rather than guess.",
    "Keep every text field under 18 words, practical and specific.",
    `Write all text fields in ${languageName(lang)}.`,
  ].join("\n");

// ---------------------------------------------------------------- queue

const queue = [];
let running = null;

function enqueue(job) {
  queue.push(job);
  pump();
  return () => {
    const i = queue.indexOf(job);
    if (i >= 0) queue.splice(i, 1);
  };
}

function pump() {
  if (running || !queue.length) return;
  running = queue.shift();
  const job = running;
  job.onStart?.();
  let text = "";
  ask(job.messages, {
    maxTokens: job.maxTokens,
    temperature: job.temperature ?? 0.2,
    format: job.format || null,
    onToken(t) {
      text += t;
      job.onToken?.(text);
    },
    onDone(d) {
      running = null;
      job.onDone?.({ ...d, text });
      pump();
    },
  });
}

export function busy() {
  return Boolean(running) || queue.length > 0;
}

// ---------------------------------------------------------------- context

function planText(plan, ranked, answers, tests) {
  const parts = ranked
    .slice(0, 10)
    .map((r) => `${r.part.id}: ${r.part.name} ${Math.round(r.p * 100)}%`)
    .join("; ");
  const done = tests
    .filter((t) => answers[t.id] === "yes" || answers[t.id] === "no")
    .map((t) => `${t.title} → ${answers[t.id] === "yes" ? t.yes : t.no}`);
  return (
    `Suspect parts (id: name, current likelihood): ${parts}\n` +
    `Tests done: ${done.length ? done.join("; ") : "none yet"}`
  );
}

function symptomsText(labels) {
  return labels.length ? `Symptoms reported: ${labels.join(", ")}` : "Symptoms reported: none";
}

function parse(text) {
  try {
    return JSON.parse(text);
  } catch {
    const m = text.match(/\{[\s\S]*\}/);
    if (m) {
      try {
        return JSON.parse(m[0]);
      } catch {}
    }
    return null;
  }
}

// ---------------------------------------------------------------- 1. review

/**
 * @returns cancel function. cb.onDone({ok, adjust: {id: {change, why}}, extra: [{name, why}], tip, seconds, error})
 */
export function reviewPlan({ plan, ranked, answers, tests, codes, symptoms, lang }, cb) {
  const ids = ranked.map((r) => r.part.id);
  const format = {
    type: "object",
    properties: {
      adjust: {
        type: "array",
        maxItems: 3,
        items: {
          type: "object",
          properties: {
            part: { type: "string", enum: ids },
            change: { type: "string", enum: ["more", "less"] },
            why: { type: "string" },
          },
          required: ["part", "change", "why"],
        },
      },
      extra: {
        type: "array",
        maxItems: 2,
        items: {
          type: "object",
          properties: { name: { type: "string" }, why: { type: "string" } },
          required: ["name", "why"],
        },
      },
      tip: { type: "string" },
    },
    required: ["adjust", "extra", "tip"],
  };
  const user =
    `${carContext({ codes })}\n${symptomsText(symptoms)}\n\n${planText(plan, ranked, answers, tests)}\n\n` +
    "Task: For THIS vehicle, which suspects should be more or less likely? Max 3, only with a real reason " +
    "(a known pattern failure for this model, or what the readings show). " +
    "Name up to 2 likely causes missing from the list (empty if none). " +
    "Give one practical tip for diagnosing this fault on this car.";

  return enqueue({
    messages: [
      { role: "system", content: SYSTEM(lang) },
      { role: "user", content: user },
    ],
    format,
    maxTokens: 300,
    onStart: cb.onStart,
    onToken: cb.onToken,
    onDone(d) {
      if (!d.ok) return cb.onDone({ ok: false, cancelled: d.cancelled, error: d.error, seconds: d.seconds });
      const j = parse(d.text);
      if (!j) return cb.onDone({ ok: false, error: "The AI answer could not be read.", seconds: d.seconds });
      const adjust = {};
      for (const a of Array.isArray(j.adjust) ? j.adjust : []) {
        if (ids.includes(a.part) && (a.change === "more" || a.change === "less")) {
          adjust[a.part] = { change: a.change, why: String(a.why || "").slice(0, 160) };
        }
      }
      const known = new Set(ranked.map((r) => r.part.name.toLowerCase()));
      const extra = (Array.isArray(j.extra) ? j.extra : [])
        .filter((x) => x && x.name && !known.has(String(x.name).toLowerCase()))
        .slice(0, 2)
        .map((x) => ({ name: String(x.name).slice(0, 70), why: String(x.why || "").slice(0, 160) }));
      cb.onDone({ ok: true, adjust, extra, tip: String(j.tip || "").slice(0, 220), seconds: d.seconds });
    },
  });
}

// ---------------------------------------------------------------- 2. next checks

export function nextChecks({ plan, ranked, answers, tests, codes, symptoms, lang }, cb) {
  const ids = ranked.map((r) => r.part.id);
  const format = {
    type: "object",
    properties: {
      checks: {
        type: "array",
        maxItems: 3,
        items: {
          type: "object",
          properties: {
            title: { type: "string" },
            how: { type: "string" },
            expect: { type: "string" },
            points_to: { type: "string", enum: [...ids, "other"] },
          },
          required: ["title", "how", "expect", "points_to"],
        },
      },
    },
    required: ["checks"],
  };
  const user =
    `${carContext({ codes })}\n${symptomsText(symptoms)}\n\n${planText(plan, ranked, answers, tests)}\n\n` +
    "Task: The tests so far have not confirmed a cause. Suggest up to 3 further checks a mechanic can do now, " +
    "cheapest and most telling first, that are not already in the tests done. For each: a short title, how to do it, " +
    "what result means a fault, and which suspect id a fault would point to (or other).";
  return enqueue({
    messages: [
      { role: "system", content: SYSTEM(lang) },
      { role: "user", content: user },
    ],
    format,
    maxTokens: 360,
    onStart: cb.onStart,
    onToken: cb.onToken,
    onDone(d) {
      if (!d.ok) return cb.onDone({ ok: false, cancelled: d.cancelled, error: d.error, seconds: d.seconds });
      const j = parse(d.text);
      const checks = (Array.isArray(j?.checks) ? j.checks : [])
        .filter((c) => c && c.title)
        .slice(0, 3)
        .map((c) => ({
          title: String(c.title).slice(0, 90),
          how: String(c.how || "").slice(0, 260),
          expect: String(c.expect || "").slice(0, 200),
          points_to: ids.includes(c.points_to) ? c.points_to : null,
        }));
      if (!checks.length) return cb.onDone({ ok: false, error: "The AI did not suggest any checks.", seconds: d.seconds });
      cb.onDone({ ok: true, checks, seconds: d.seconds });
    },
  });
}

// ---------------------------------------------------------------- 3. step hint

export function stepHint({ test, lang }, cb) {
  const car = vehicleName() || "this car (make and model unknown)";
  const user =
    `Vehicle: ${car}\nStep: ${test.title}\nHow: ${test.how.join(" ")}\n\n` +
    "In 2 or 3 short sentences: where the relevant part is on this vehicle and any vehicle-specific trick, " +
    "spec or common mistake for this step. If you don't know this vehicle, give the general tip and say so.";
  return enqueue({
    messages: [
      { role: "system", content: SYSTEM(lang) },
      { role: "user", content: user },
    ],
    maxTokens: 120,
    temperature: 0.3,
    onStart: cb.onStart,
    onToken: cb.onToken,
    onDone: cb.onDone,
  });
}
