// Live Overview layout: sorts the streamed sensor cards into labelled groups
// (driving, fuel & air, temperatures, ...) in a fixed order, and moves
// sensors the car does not report ("no data") into a folded section at the
// bottom, so the screen is not a wall of "N/A" cards in random order.

import { getExplainLanguage } from "./explain/panel.js";

const LANG_INDEX = { en: 0, es: 1, fa: 2, zh: 3, ru: 4 };

// [en, es, fa, zh, ru]
const GROUPS = [
  {
    id: "driving",
    title: ["Driving", "Conducción", "رانندگی", "行驶", "Движение"],
    sub: [
      "Speed, engine revs, load and pedal / throttle position",
      "Velocidad, revoluciones, carga y posición del pedal",
      "سرعت، دور موتور، بار و موقعیت پدال",
      "车速、转速、负荷与油门位置",
      "Скорость, обороты, нагрузка и положение педали",
    ],
    match: /^(Vehicle Speed|Engine Speed|Engine Load|Throttle|Relative Throttle|Abs\. Throttle|Accelerator Pedal|Turbocharger RPM|Engine Runtime)/i,
  },
  {
    id: "power",
    title: ["Engine power", "Potencia del motor", "قدرت موتور", "发动机动力", "Мощность двигателя"],
    sub: [
      "Torque the engine is producing and what is being asked of it",
      "Par que entrega el motor y el que se le pide",
      "گشتاور تولیدی موتور و گشتاور درخواستی",
      "发动机输出扭矩与需求扭矩",
      "Крутящий момент двигателя и запрошенный момент",
    ],
    match: /Torque|Timing Advance|Boost/i,
  },
  {
    id: "fuel",
    title: ["Fuel & air", "Combustible y aire", "سوخت و هوا", "燃油与进气", "Топливо и воздух"],
    sub: [
      "How much air and fuel the engine uses, and the fuel-trim corrections",
      "Aire y combustible que usa el motor y sus correcciones",
      "میزان هوا و سوخت مصرفی موتور و اصلاحات سوخت",
      "发动机进气量、燃油量及燃油修正",
      "Расход воздуха и топлива, топливные коррекции",
    ],
    match: /^(?!.*Temp\.).*(Fuel|MAF|Intake|Barometric|Ethanol|AFR Value)/i,
  },
  {
    id: "temps",
    title: ["Temperatures", "Temperaturas", "دماها", "温度", "Температуры"],
    sub: [
      "Coolant, oil, intake air and outside air",
      "Refrigerante, aceite, aire de admisión y exterior",
      "مایع خنک‌کننده، روغن، هوای ورودی و هوای بیرون",
      "冷却液、机油、进气与环境温度",
      "Охлаждающая жидкость, масло, впускной и наружный воздух",
    ],
    match: /Temp\./i,
  },
  {
    id: "emissions",
    title: ["Exhaust & emissions", "Escape y emisiones", "اگزوز و آلایندگی", "排气与排放", "Выхлоп и выбросы"],
    sub: [
      "Oxygen sensors, catalytic converter, EGR and fuel-vapour (EVAP) system",
      "Sensores de oxígeno, catalizador, EGR y sistema EVAP",
      "سنسورهای اکسیژن، کاتالیست، EGR و سیستم EVAP",
      "氧传感器、三元催化、EGR 与 EVAP 系统",
      "Датчики кислорода, катализатор, EGR и система EVAP",
    ],
    match: /O2 Sensor|Catalyst|EGR|EVAP/i,
  },
  {
    id: "service",
    title: ["Electrical & service", "Eléctrico y mantenimiento", "برق و سرویس", "电气与保养", "Электрика и обслуживание"],
    sub: [
      "Battery / module voltage, mileage, oil life and history since codes were cleared",
      "Voltaje, kilometraje, vida del aceite e historial desde el borrado de códigos",
      "ولتاژ، کارکرد، عمر روغن و سابقه از پاک شدن کدها",
      "电压、里程、机油寿命及清码后记录",
      "Напряжение, пробег, ресурс масла и история после сброса кодов",
    ],
    match: /Voltage|Odometer|Oil Life|Codes Cleared|Check Engine|Oil Pressure/i,
  },
  {
    id: "custom",
    title: ["Your PIDs", "Tus PID", "PIDهای شما", "自定义 PID", "Ваши PID"],
    sub: [
      "Parameters you added yourself",
      "Parámetros que agregaste",
      "پارامترهایی که خودتان اضافه کرده‌اید",
      "您自行添加的参数",
      "Параметры, добавленные вами",
    ],
    match: null, // anything that matched no other group
  },
];

const NO_DATA = {
  title: [
    "Not reported by this car",
    "No disponibles en este vehículo",
    "توسط این خودرو گزارش نمی‌شود",
    "此车辆未提供",
    "Не передаются этим автомобилем",
  ],
  sub: [
    "The car did not answer for these sensors. That is normal: no car supports all of them.",
    "El vehículo no respondió para estos sensores. Es normal: ningún vehículo los admite todos.",
    "خودرو برای این سنسورها پاسخی نداد. این طبیعی است؛ هیچ خودرویی همه را پشتیبانی نمی‌کند.",
    "车辆未返回这些传感器的数据。这很正常：没有车辆支持全部传感器。",
    "Автомобиль не ответил по этим датчикам. Это нормально: ни одна машина не поддерживает их все.",
  ],
};

const DEMO_NOTE = [
  "Demo mode: these are random samples from a recording, not a live car, so values jump around.",
  "Modo demo: son muestras aleatorias de una grabación, no un vehículo real; los valores saltan.",
  "حالت دمو: این‌ها نمونه‌های تصادفی از یک ضبط هستند، نه خودروی واقعی؛ مقادیر جابه‌جا می‌شوند.",
  "演示模式：这些是录制数据中的随机样本，并非实时车辆，因此数值会跳动。",
  "Демо-режим: это случайные выборки из записи, а не живой автомобиль, поэтому значения скачут.",
];

function L(arr, lang = getExplainLanguage()) {
  return arr[LANG_INDEX[lang] ?? 0] ?? arr[0];
}

function groupFor(name) {
  for (const g of GROUPS) {
    if (g.match && g.match.test(name)) return g;
  }
  return GROUPS[GROUPS.length - 1];
}

function root() {
  return document.getElementById("dashboard-cards");
}

function buildSection(id, title, sub, folded) {
  const section = document.createElement(folded ? "details" : "section");
  section.className = "dash-group" + (folded ? " dash-nodata" : "");
  section.dataset.group = id;

  const head = document.createElement(folded ? "summary" : "div");
  head.className = "dash-group-head";
  const h = document.createElement("h4");
  h.textContent = title;
  const count = document.createElement("span");
  count.className = "dash-count";
  const p = document.createElement("p");
  p.className = "dash-group-sub";
  p.textContent = sub;
  head.append(h, count, p);

  const grid = document.createElement("div");
  grid.className = "grid dash-grid";

  section.append(head, grid);
  return section;
}

function ensureNote() {
  const r = root();
  let note = r.querySelector(".dash-demo-note");
  if (!note) {
    note = document.createElement("div");
    note.className = "dash-demo-note";
    r.prepend(note);
  }
  note.textContent = L(DEMO_NOTE);
  note.style.display = window.connectionPort === "DEMO MODE" ? "block" : "none";
}

function ensureSection(groupId) {
  const r = root();
  let section = r.querySelector(`.dash-group[data-group="${groupId}"]`);
  if (section) return section;

  if (groupId === "nodata") {
    section = buildSection("nodata", L(NO_DATA.title), L(NO_DATA.sub), true);
    r.appendChild(section);
    return section;
  }

  const idx = GROUPS.findIndex((g) => g.id === groupId);
  const g = GROUPS[idx];
  section = buildSection(g.id, L(g.title), L(g.sub), false);

  // keep sections in GROUPS order, with "not reported" always last
  const later = Array.from(r.querySelectorAll(".dash-group")).find((s) => {
    if (s.dataset.group === "nodata") return true;
    return GROUPS.findIndex((x) => x.id === s.dataset.group) > idx;
  });
  r.insertBefore(section, later || null);
  return section;
}

function updateCounts() {
  root()
    .querySelectorAll(".dash-group")
    .forEach((s) => {
      const n = s.querySelector(".dash-grid").children.length;
      s.querySelector(".dash-count").textContent = n ? String(n) : "";
      s.style.display = n ? "" : "none";
    });
}

/**
 * Put a card in the right group. Cards keep the order they were first seen
 * in within a group, except that cards with data always sit in their group
 * and cards without data sit in the folded section.
 */
export function placeCard(card, hasData) {
  ensureNote();
  const groupId = hasData ? groupFor(card.dataset.name).id : "nodata";
  if (card.dataset.group === groupId && card.isConnected) return;

  card.dataset.group = groupId;
  const grid = ensureSection(groupId).querySelector(".dash-grid");
  grid.appendChild(card);
  updateCounts();
}

export function findCard(name) {
  const lower = name.toLowerCase();
  return Array.from(root().querySelectorAll(".card")).find(
    (c) => (c.dataset.name || "").toLowerCase() === lower,
  );
}

export function relabelDashboard(lang = getExplainLanguage()) {
  const r = root();
  if (!r) return;
  r.querySelectorAll(".dash-group").forEach((s) => {
    const id = s.dataset.group;
    const src = id === "nodata" ? NO_DATA : GROUPS.find((g) => g.id === id);
    if (!src) return;
    s.querySelector("h4").textContent = L(src.title, lang);
    s.querySelector(".dash-group-sub").textContent = L(src.sub, lang);
  });
  const note = r.querySelector(".dash-demo-note");
  if (note) note.textContent = L(DEMO_NOTE, lang);
}

/** Show or hide the demo explanation when the connection changes. */
export function refreshDashboardNote() {
  if (root()) ensureNote();
}
