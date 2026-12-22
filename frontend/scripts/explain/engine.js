// Trouble-code explanation engine.
//
// Turns a DTC (code + official English description) into a structured,
// localized explanation for one of two audiences:
//   - "mechanic":   technical fault logic, ranked causes, test procedure
//   - "enthusiast": plain-language meaning, drivability advice, DIY steps
//
// It works for every code in the database by classifying the description
// into a component (what part) and a fault type (what went wrong), then
// composing locale strings for both. No network access is required.

import en from "./locales/en.js";
import es from "./locales/es.js";
import fa from "./locales/fa.js";
import zh from "./locales/zh.js";
import ru from "./locales/ru.js";

export const LOCALES = { en, es, fa, zh, ru };
export const LANGUAGE_ORDER = ["en", "es", "fa", "zh", "ru"];
export const MODES = ["enthusiast", "mechanic"];

// Order matters: the first match wins.
const COMPONENT_RULES = [
  ["misfire", /misfire/i],
  ["catalyst", /catalyst|catalytic/i],
  ["o2", /\bO2S?\b|HO2S|oxygen sensor|A\/F sensor|air[\s/-]*fuel ratio sensor|lambda/i],
  ["secondaryAir", /secondary air/i],
  ["egr", /exhaust gas recirculation|\bEGR\b/i],
  ["evap", /\bEVAP\b|evaporative|purge|canister|fuel cap|gas cap|fuel tank pressure|vapou?r/i],
  ["turbo", /turbo|boost|supercharg|wastegate|charge air cooler/i],
  ["cam", /camshaft|cam position|valve timing|\bVVT\b|timing over|phaser/i],
  ["crank", /crank/i],
  ["knock", /knock|detonation/i],
  ["maf", /mass (or volume )?air ?flow|\bMAF\b|\bair ?flow\b/i],
  ["map", /manifold absolute|\bMAP\b|barometric|manifold pressure/i],
  ["iat", /intake air temp|\bIAT\b|charge air temp/i],
  ["ect", /coolant|thermostat|\bECT\b|cylinder head temp/i],
  ["injector", /injector/i],
  ["ignition", /ignition coil|spark|\bignition\b/i],
  ["fuelSystem", /too lean|too rich|fuel trim|fuel system/i],
  ["fuelPump", /fuel pump|fuel pressure|fuel rail|fuel delivery/i],
  ["fuelLevel", /fuel level/i],
  ["idle", /\bidle\b|\bIAC\b/i],
  ["tps", /throttle|pedal position|accelerator/i],
  ["airbag", /air ?bag|\bSRS\b|restraint|squib|pretension|seat ?belt|deployment|occupant/i],
  ["abs", /\bABS\b|wheel speed|brake|traction|stability|\byaw\b/i],
  ["vss", /vehicle speed|output shaft speed|input shaft speed|turbine speed|\bVSS\b/i],
  ["transmission", /transmission|shift|torque converter|\bgear\b|clutch|transfer case|\bTCM\b|\bTCC\b|line pressure|pressure control solenoid/i],
  ["network", /communication|\bCAN\b|\bbus\b|network|J1850|\bSCP\b|\bLIN\b|invalid data|missing data|missing message/i],
  ["ecu", /control module|\bECM\b|\bPCM\b|processor|memory|checksum|\bROM\b|\bRAM\b|programming|internal (control )?module/i],
  ["voltage", /system voltage|battery|charging system|generator|alternator/i],
  ["ac", /A\/C|refrigerant|compressor|climate|HVAC|blower|blend door|evaporator/i],
  ["lighting", /lamp|light|bulb|headl|turn signal/i],
];

const FAULT_RULES = [
  ["misfire", /misfire/i],
  ["lean", /\blean\b/i],
  ["rich", /\brich\b/i],
  ["efficiency", /efficiency/i],
  ["leak", /\bleak/i],
  ["lostComm", /lost communication|no communication|bus off/i],
  ["invalidData", /invalid|missing data|missing message|implausible/i],
  ["timing", /over-?advanced|over-?retarded|timing over/i],
  ["correlation", /correlation|swapped|disagree|mismatch/i],
  ["slowResponse", /slow response|response time|delayed response/i],
  ["noSignal", /no signal|no pulses?|no activity|no response/i],
  ["intermittent", /intermittent|erratic|noisy/i],
  ["stuck", /stuck|stall(ed)?\b|jammed|seized/i],
  ["shortGround", /short(ed)? to (ground|gnd)|grounded/i],
  ["shortBattery", /short(ed)? to (battery|vbat|b\+|power|voltage)|shorted high/i],
  ["open", /\bopen\b/i],
  ["range", /range|performance|plausib|higher than expected|lower than expected|below threshold|above threshold|insufficient|excessive/i],
  ["low", /\blow\b/i],
  ["high", /\bhigh\b/i],
  ["circuit", /circuit|\bckt\b|failure|fault/i],
];

const SYSTEM_FALLBACK = { P: "powertrain", C: "chassis", B: "body", U: "network" };

const SEVERITY_BY_COMPONENT = {
  airbag: "critical",
  misfire: "high",
  crank: "high",
  cam: "high",
  fuelPump: "high",
  transmission: "high",
  abs: "high",
  ecu: "high",
  tps: "high",
  turbo: "high",
  voltage: "high",
  injector: "high",
  ignition: "high",
  fuelSystem: "medium",
  catalyst: "medium",
  o2: "medium",
  maf: "medium",
  map: "medium",
  ect: "medium",
  knock: "medium",
  egr: "medium",
  idle: "medium",
  vss: "medium",
  network: "medium",
  powertrain: "medium",
  chassis: "medium",
  evap: "low",
  iat: "low",
  fuelLevel: "low",
  secondaryAir: "low",
  ac: "low",
  lighting: "low",
  body: "low",
};

const SEVERITY_RANK = { low: 0, medium: 1, high: 2, critical: 3 };

/** Parse the structure of a code such as "P0301". */
export function parseCode(code) {
  const c = String(code || "").trim().toUpperCase();
  const system = /^[PCBU]/.test(c) ? c[0] : "P";
  const d1 = c[1] || "0";
  const d2 = c[2] || "0";

  let generic;
  if (system === "P") {
    generic = d1 === "0" || d1 === "2" || (d1 === "3" && parseInt(d2, 16) >= 4);
  } else {
    generic = d1 === "0" || d1 === "3";
  }

  const subsystemKey =
    system === "P" && /[0-9A]/.test(d2) ? "P" + d2 : "other";

  return { code: c, system, generic, subsystemKey };
}

/** Classify an official description into component, fault type and extras. */
export function classify(code, description) {
  const parsed = parseCode(code);
  const desc = String(description || "");
  const known = desc && !/^none$/i.test(desc) && !/reserved/i.test(desc);

  // Fault phrases like "Short to Battery" must not count as the component.
  const compDesc = desc.replace(/short(ed)? to (battery|vbat|b\+|power|voltage|ground|gnd)/gi, "");
  let component = null;
  if (/lost communication|no communication|invalid data|missing message/i.test(desc)) {
    component = "network";
  } else {
    for (const [id, re] of COMPONENT_RULES) {
      if (re.test(compDesc)) {
        component = id;
        break;
      }
    }
  }
  if (!component) component = SYSTEM_FALLBACK[parsed.system];

  let fault = "general";
  for (const [id, re] of FAULT_RULES) {
    if (re.test(desc)) {
      fault = id;
      break;
    }
  }

  const cylMatch = desc.match(/cylinder\s*(\d+)/i);
  const cylinder = cylMatch ? parseInt(cylMatch[1], 10) : null;

  let severity = SEVERITY_BY_COMPONENT[component] || "medium";
  if (/oil pressure|overheat|over ?temp/i.test(desc)) severity = "critical";
  // Wiring faults on the airbag system stay critical; a random misfire is
  // the most damaging misfire case for the catalytic converter.
  if (component === "misfire" && /random|multiple/i.test(desc)) severity = "high";
  if (component === "network" && /ECM|PCM|TCM|ABS|BCM/i.test(desc)) severity = "high";

  return { ...parsed, known, component, fault, cylinder, severity };
}

function fmt(str, vars = {}) {
  return String(str ?? "").replace(/\{(\w+)\}/g, (_, k) =>
    vars[k] !== undefined ? vars[k] : `{${k}}`,
  );
}

// Look up a dotted path in the chosen locale, falling back to English.
function pick(lang, path) {
  const get = (obj) =>
    path.split(".").reduce((o, k) => (o == null ? undefined : o[k]), obj);
  const v = get(LOCALES[lang]);
  return v === undefined || v === "" ? get(en) : v;
}

function unique(list) {
  return [...new Set(list.filter(Boolean))];
}

/**
 * Build a localized explanation.
 * @param {{name:string, description:string, permanant?:boolean}} dtc
 * @param {string} lang  one of LANGUAGE_ORDER
 * @param {"mechanic"|"enthusiast"} mode
 */
export function explain(dtc, lang = "en", mode = "enthusiast") {
  if (!LOCALES[lang]) lang = "en";
  const info = classify(dtc.name, dtc.description);
  const t = (p) => pick(lang, p);
  const comp = (k) => t(`components.${info.component}.${k}`);
  const fault = (k) => t(`faults.${info.fault}.${k}`);
  const statusKey = dtc.permanant ? "permanent" : "stored";

  const details = [];
  if (info.cylinder) details.push(fmt(t("generic.cylinder"), { n: info.cylinder }));

  const facts = [
    [t("ui.system"), t(`systems.${info.system}`)],
    [t("ui.subsystem"), t(`subsystems.${info.subsystemKey}`)],
    [t("ui.codeType"), t(`codeTypes.${info.generic ? "generic" : "manufacturer"}`)],
    [t("ui.component"), comp("name") + (details.length ? ` · ${details.join(" · ")}` : "")],
    [t("ui.faultType"), fault("label")],
  ];

  let sections;
  if (mode === "mechanic") {
    const S = (k) => t(`sections.mechanic.${k}`);
    // Faults like misfire/lean/leak already describe the component, so its
    // own cause list would only repeat them in other words.
    const specific = ["misfire", "lean", "rich", "efficiency", "leak", "timing"].includes(info.fault);
    const causes = unique([...fault("causes"), ...(specific ? [] : comp("causes"))]).slice(0, 6);
    const procedure = unique([
      t("generic.firstStep"),
      ...fault("checks"),
      ...comp("checks"),
      t("generic.verifyStep"),
      info.generic && info.known ? null : t("generic.tsbStep"),
    ]);
    sections = [
      { title: S("logic"), kind: "text", body: info.known ? fault("tech") : t("generic.unknownTech") },
      { title: S("causes"), kind: "list", body: causes },
      { title: S("procedure"), kind: "steps", body: procedure },
      { title: S("status"), kind: "note", body: t(`status.${statusKey}.mechanic`) },
    ];
  } else {
    const S = (k) => t(`sections.enthusiast.${k}`);
    const isWiring = ["open", "shortGround", "shortBattery", "low", "high", "intermittent", "circuit"].includes(info.fault);
    sections = [
      {
        title: S("plain"),
        kind: "text",
        body: info.known ? `${comp("what")} ${fault("plain")}` : t("generic.unknownPlain"),
      },
      { title: S("drive"), kind: "callout", body: t(`severity.${info.severity}.drive`) },
      { title: S("symptoms"), kind: "list", body: comp("symptoms") },
      { title: S("causes"), kind: "list", body: comp("causes") },
      {
        title: S("diy"),
        kind: "steps",
        body: unique([...comp("diy"), isWiring ? t("generic.diyVisual") : null, t("generic.diyScan")]),
      },
      { title: S("pro"), kind: "text", body: t(`severity.${info.severity}.pro`) },
      { title: S("status"), kind: "note", body: t(`status.${statusKey}.enthusiast`) },
    ];
  }

  return {
    lang,
    dir: t("meta.dir"),
    mode,
    code: info.code,
    severity: info.severity,
    severityLabel: t(`severity.${info.severity}.label`),
    title: comp("name"),
    faultLabel: fault("label"),
    officialDescription: dtc.description,
    statusLabel: t(`ui.${statusKey}`),
    facts,
    sections,
    info,
  };
}

/** Summary used by the list view: severity + localized short title. */
export function summarize(dtc, lang = "en") {
  const info = classify(dtc.name, dtc.description);
  return {
    severity: info.severity,
    severityRank: SEVERITY_RANK[info.severity],
    severityLabel: pick(lang, `severity.${info.severity}.label`),
    title: pick(lang, `components.${info.component}.name`),
    faultLabel: pick(lang, `faults.${info.fault}.label`),
  };
}

export function uiString(lang, key, vars) {
  return fmt(pick(lang, `ui.${key}`), vars);
}
