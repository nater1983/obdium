// Repair knowledge base for the guided repair planner.
//
// Everything here is deterministic and offline, so a plan appears the moment
// codes are read. The AI only adjusts it for the specific car afterwards.
//
// PARTS   – things that might need repair or replacement, with a typical
//           parts + labour cost range (USD) and labour hours.
// TESTS   – checks a mechanic can do. Each is a yes/no question. `yes` maps
//           a part to P(answer is "yes" | that part is the cause); parts not
//           listed use `base`. The planner uses these numbers to rank the
//           parts after every answer and to pick the most useful next test.
// FAMILIES – groups of codes with the same diagnostic logic: which parts to
//           suspect (prior weights), which tests apply, common wrong fixes.
//
// The figures are rules of thumb from common failure patterns, not factory
// data: the plan always tells the mechanic to confirm before replacing.

// ---------------------------------------------------------------- parts

export const PARTS = {
  vacuum_leak: { name: "Vacuum / intake air leak", detail: "Intake gasket, cracked hose, intake boot after the MAF", cost: [20, 350], hours: 1 },
  pcv: { name: "PCV valve or hose", cost: [15, 120], hours: 0.5 },
  maf: { name: "MAF sensor (dirty or failed)", detail: "Try MAF cleaner first (about $10)", cost: [10, 320], hours: 0.3 },
  map_sensor: { name: "MAP sensor or its vacuum hose", cost: [30, 200], hours: 0.5 },
  iat_sensor: { name: "Intake air temperature sensor", cost: [20, 120], hours: 0.3 },
  air_filter: { name: "Clogged air filter / intake restriction", cost: [15, 60], hours: 0.2 },
  fuel_pump: { name: "Fuel pump (weak)", cost: [300, 950], hours: 2.5 },
  fuel_filter: { name: "Fuel filter / strainer", cost: [30, 180], hours: 0.8 },
  fuel_regulator: { name: "Fuel pressure regulator", cost: [60, 350], hours: 1 },
  injectors: { name: "Fuel injectors (clogged or leaking)", cost: [150, 900], hours: 2 },
  injector_cyl: { name: "Fuel injector on that cylinder", cost: [80, 400], hours: 1.5 },
  exhaust_leak: { name: "Exhaust leak before the O2 sensor", cost: [80, 450], hours: 1 },
  o2_up: { name: "Upstream O2 / air-fuel sensor", cost: [80, 350], hours: 0.5 },
  o2_down: { name: "Downstream O2 sensor", cost: [60, 260], hours: 0.5 },
  o2_sensor: { name: "The O2 sensor named in the code", cost: [70, 350], hours: 0.5 },
  o2_heater_circuit: { name: "O2 heater fuse, relay or wiring", cost: [0, 150], hours: 1 },
  catalyst: { name: "Catalytic converter", cost: [600, 2500], hours: 1.5 },
  engine_problem: { name: "Engine fault upstream (misfire / rich running)", detail: "Damages the converter; fix first", cost: [50, 600], hours: 1.5 },
  ignition_coil: { name: "Ignition coil (or plug boot)", cost: [40, 250], hours: 0.3 },
  spark_plug: { name: "Spark plug(s)", cost: [20, 300], hours: 1 },
  compression: { name: "Low compression (valves, rings, head gasket)", cost: [800, 4500], hours: 8 },
  thermostat: { name: "Thermostat (stuck open)", cost: [60, 320], hours: 1 },
  ect_sensor: { name: "Coolant temperature sensor", cost: [30, 150], hours: 0.5 },
  coolant_low: { name: "Low coolant / air in the system", cost: [10, 100], hours: 0.5 },
  gas_cap: { name: "Fuel cap or filler-neck seal", cost: [15, 60], hours: 0.1 },
  purge_valve: { name: "EVAP purge valve", cost: [40, 250], hours: 0.7 },
  vent_valve: { name: "EVAP vent valve / filter", cost: [50, 300], hours: 1 },
  evap_hose: { name: "EVAP hose, line or canister", cost: [50, 650], hours: 1.5 },
  egr_valve: { name: "EGR valve", cost: [150, 550], hours: 1.5 },
  egr_passages: { name: "Clogged EGR passages", cost: [100, 450], hours: 2 },
  egr_sensor: { name: "EGR pressure / position sensor", cost: [40, 220], hours: 0.5 },
  cam_sensor: { name: "Camshaft position sensor", cost: [40, 250], hours: 0.7 },
  crank_sensor: { name: "Crankshaft position sensor", cost: [40, 300], hours: 1 },
  reluctor: { name: "Tone wheel / reluctor ring", cost: [100, 900], hours: 4 },
  vvt_solenoid: { name: "VVT oil control solenoid", cost: [60, 320], hours: 1 },
  oil_low: { name: "Low, dirty or wrong engine oil", cost: [40, 120], hours: 0.5 },
  timing_chain: { name: "Stretched timing chain / jumped belt", cost: [800, 2800], hours: 8 },
  throttle_body: { name: "Throttle body (dirty or failed)", detail: "Clean and relearn first", cost: [10, 650], hours: 1 },
  tps: { name: "Throttle / pedal position sensor", cost: [40, 300], hours: 0.7 },
  idle_relearn: { name: "Idle / throttle relearn needed", cost: [0, 80], hours: 0.3 },
  knock_sensor: { name: "Knock sensor", cost: [80, 450], hours: 2 },
  real_knock: { name: "Real knock or noise (fuel, carbon, loose shield)", cost: [0, 400], hours: 1 },
  battery: { name: "Battery", cost: [120, 260], hours: 0.3 },
  alternator: { name: "Alternator", cost: [250, 750], hours: 1.5 },
  battery_cables: { name: "Battery terminals / ground straps", cost: [0, 90], hours: 0.5 },
  can_wiring: { name: "CAN bus wiring or connector", cost: [0, 350], hours: 2 },
  module_power: { name: "Module power or ground (fuse)", cost: [0, 120], hours: 1 },
  module: { name: "The control module itself", cost: [300, 1300], hours: 1.5 },
  aftermarket: { name: "Aftermarket device on the bus", detail: "Remote start, alarm, stereo, tracker", cost: [0, 50], hours: 0.5 },
  wheel_speed_sensor: { name: "Wheel speed sensor", cost: [40, 220], hours: 0.7 },
  wiring: { name: "Wiring or connector fault", detail: "Chafed, corroded, pushed-out pin", cost: [0, 250], hours: 1 },
  sensor: { name: "The {component} sensor / actuator", cost: [40, 350], hours: 0.7 },
  ecm: { name: "Engine computer (ECM / PCM)", detail: "Rare: rule everything else out", cost: [400, 1500], hours: 1.5 },
};

// ---------------------------------------------------------------- live data helpers

const num = (r, re) => {
  for (const x of r) if (re.test(x.name)) {
    const v = parseFloat(x.value);
    if (Number.isFinite(v)) return v;
  }
  return null;
};
const RPM = /^Engine Speed$/;
const STFT1 = /^Short Term Fuel Trim \(Bank 1\)$/;
const LTFT1 = /^Long Term Fuel Trim \(Bank 1\)$/;
const STFT2 = /^Short Term Fuel Trim \(Bank 2\)$/;
const LTFT2 = /^Long Term Fuel Trim \(Bank 2\)$/;
const COOLANT = /^Coolant Temp\.?( \(Sensors: A\))?$/;
const VOLT = /^Control Module Voltage$/;
const MAF = /^MAF Airflow Rate$/;
const MAP = /^Intake Manifold Abs\. Pressure$/;
const O2_UP = /^O2 Sensor \(1\) Voltage \(1\)$/;
const O2_DOWN = /^O2 Sensor \(2\) Voltage \(1\)$/;
const TPS = /^Abs\. Throttle Pos\.$|^Throttle Pos/;

function trims(r) {
  const s1 = num(r, STFT1), l1 = num(r, LTFT1), s2 = num(r, STFT2), l2 = num(r, LTFT2);
  const b1 = s1 != null || l1 != null ? (s1 || 0) + (l1 || 0) : null;
  const b2 = s2 != null || l2 != null ? (s2 || 0) + (l2 || 0) : null;
  return { b1, b2 };
}
const pct = (v) => `${v > 0 ? "+" : ""}${Math.round(v)} %`;

// A live check returns { values: [[label, text]], verdict: "yes"|"no"|null, note }.
export const LIVE = {
  trimsIdle(r) {
    const rpm = num(r, RPM);
    const { b1, b2 } = trims(r);
    if (b1 == null && b2 == null) return null;
    const values = [];
    if (rpm != null) values.push(["Engine speed", `${Math.round(rpm)} rpm`]);
    if (b1 != null) values.push(["Total trim B1", pct(b1)]);
    if (b2 != null) values.push(["Total trim B2", pct(b2)]);
    const note = rpm != null && rpm < 1100
      ? "Now at idle. Note the trims, then hold 2500 rpm and compare."
      : "Hold 2500 rpm and compare with the idle numbers.";
    return { values, verdict: null, note };
  },
  mafIdle(r) {
    const maf = num(r, MAF), rpm = num(r, RPM);
    if (maf == null) return null;
    const values = [["MAF", `${maf.toFixed(1)} g/s`]];
    if (rpm != null) values.push(["Engine speed", `${Math.round(rpm)} rpm`]);
    return { values, verdict: null, note: "Compare with about 1 g/s per litre of displacement at warm idle." };
  },
  coolantWarm(r) {
    const t = num(r, COOLANT);
    if (t == null) return null;
    const verdict = t >= 82 ? "no" : null;
    return {
      values: [["Coolant", `${Math.round(t)} °C`]],
      verdict,
      note: verdict === "no" ? "Engine has reached normal temperature: the thermostat closes." : "Keep watching while it warms up (target 85–105 °C).",
    };
  },
  coolantCold(r) {
    const t = num(r, COOLANT), rpm = num(r, RPM);
    if (t == null) return null;
    return {
      values: [["Coolant", `${Math.round(t)} °C`], ...(rpm != null ? [["Engine speed", `${Math.round(rpm)} rpm`]] : [])],
      verdict: null,
      note: "Engine warm? It should read 85–105 °C. Compare with an IR thermometer at the thermostat housing.",
    };
  },
  chargingVoltage(r) {
    const v = num(r, VOLT), rpm = num(r, RPM);
    if (v == null) return null;
    let verdict = null;
    if (rpm != null && rpm > 500) verdict = v < 13.2 || v > 14.8 ? "yes" : "no";
    return {
      values: [["Module voltage", `${v.toFixed(2)} V`], ...(rpm != null ? [["Engine speed", `${Math.round(rpm)} rpm`]] : [])],
      verdict,
      note: rpm != null && rpm > 500 ? "Engine running: normal is 13.5–14.7 V." : "Start the engine to judge charging (13.5–14.7 V).",
    };
  },
  batteryVoltage(r) {
    const v = num(r, VOLT), rpm = num(r, RPM);
    if (v == null) return null;
    const running = rpm != null && rpm > 500;
    const ok = running ? v >= 13.2 && v <= 14.8 : v >= 12.3;
    return {
      values: [["Module voltage", `${v.toFixed(2)} V`]],
      verdict: ok ? "yes" : "no",
      note: running ? "Running: 13.5–14.7 V is normal." : "Engine off: 12.4 V or more is normal.",
    };
  },
  mapCheck(r) {
    const m = num(r, MAP), rpm = num(r, RPM);
    if (m == null) return null;
    let verdict = null;
    if (rpm != null && rpm > 500 && rpm < 1100) verdict = m < 20 || m > 50 ? "yes" : "no";
    return {
      values: [["MAP", `${Math.round(m)} kPa`], ...(rpm != null ? [["Engine speed", `${Math.round(rpm)} rpm`]] : [])],
      verdict,
      note: "Key on, engine off ≈ barometric (about 100 kPa at sea level). Warm idle ≈ 25–40 kPa.",
    };
  },
  o2Up(r) {
    const v = num(r, O2_UP);
    if (v == null) return null;
    return { values: [["Upstream O2 (B1S1)", `${v.toFixed(2)} V`]], verdict: null, note: "Should swing between about 0.1 and 0.9 V several times in 10 s at 2500 rpm." };
  },
  o2Down(r) {
    const v = num(r, O2_DOWN), u = num(r, O2_UP);
    if (v == null) return null;
    return {
      values: [["Downstream O2 (B1S2)", `${v.toFixed(2)} V`], ...(u != null ? [["Upstream O2 (B1S1)", `${u.toFixed(2)} V`]] : [])],
      verdict: null,
      note: "A healthy converter keeps the downstream sensor fairly steady (about 0.5–0.8 V).",
    };
  },
  throttle(r) {
    const t = num(r, TPS);
    if (t == null) return null;
    return { values: [["Throttle position", `${Math.round(t)} %`]], verdict: null, note: "Press the pedal slowly with the key on: the value should rise smoothly with no jumps or drop-outs." };
  },
};

// ---------------------------------------------------------------- tests

export const TESTS = {
  // ----- shared wiring / circuit tests
  visual_wiring: {
    title: "Inspect the {component} connector and wiring",
    tool: "Eyes, flashlight", minutes: 5,
    how: ["Unplug the connector: look for green corrosion, bent or pushed-out pins.", "Follow the harness: chafing on brackets, melted near the exhaust, rodent damage.", "Check the connector lock and seal."],
    q: "Did you find damage, corrosion or a loose pin?", yes: "Found damage", no: "Looks good",
    lik: { wiring: 0.8, sensor: 0.12 }, base: 0.05,
  },
  wiggle: {
    title: "Wiggle test with live data",
    tool: "Scan tool (this app)", minutes: 5,
    how: ["Open the reading for this sensor on the Live screen.", "Wiggle the connector and harness section by section.", "Watch for drop-outs or the code coming back."],
    q: "Does the reading jump or drop out while wiggling?", yes: "It drops out", no: "Stays steady",
    lik: { wiring: 0.7, sensor: 0.2 }, base: 0.05,
  },
  ref_ground: {
    title: "Check reference voltage and ground at the connector",
    tool: "Multimeter, back-probe pins", minutes: 10,
    how: ["Key on, engine off. Back-probe the connector (do not pierce wires).", "Reference: usually 5.0 V (or 12 V for heaters/actuators).", "Ground: less than 0.1 V drop to battery negative."],
    spec: "5 V reference ±0.2 V · ground drop < 0.1 V",
    q: "Is the reference or ground out of spec?", yes: "Out of spec", no: "Both good",
    lik: { wiring: 0.75, module_power: 0.8, ecm: 0.6, sensor: 0.05 }, base: 0.05,
  },
  signal_check: {
    title: "Check the sensor signal against spec",
    tool: "Multimeter or scope, service data", minutes: 10,
    how: ["With good reference and ground, back-probe the signal wire.", "Compare with the reading the app shows and the spec for the condition (temperature, position, rpm)."],
    q: "Is the signal wrong even with good reference and ground?", yes: "Signal wrong", no: "Signal OK",
    lik: { sensor: 0.85, wiring: 0.2, reluctor: 0.5 }, base: 0.08,
  },

  // ----- air / fuel
  trims_idle_rpm: {
    title: "Compare fuel trims at idle and at 2500 rpm",
    tool: "Scan tool (this app)", minutes: 5, live: "trimsIdle",
    how: ["Warm engine. Note total trim (short + long term) at idle.", "Hold 2500 rpm for 30 s and note it again."],
    spec: "Within ±10 % is normal. Lean at idle that improves at 2500 rpm = air leak. Lean everywhere = fuel delivery or MAF.",
    q: "Do the trims get much closer to 0 at 2500 rpm?", yes: "Better at 2500", no: "Same or worse",
    lik: { vacuum_leak: 0.85, pcv: 0.8, exhaust_leak: 0.5, maf: 0.25, fuel_pump: 0.15, fuel_filter: 0.15, injectors: 0.3, o2_up: 0.3, egr_valve: 0.6 }, base: 0.35,
  },
  smoke_intake: {
    title: "Smoke test the intake",
    tool: "Smoke machine (or careful propane enrichment)", minutes: 15,
    how: ["Block the intake after the air filter, feed smoke into a vacuum port.", "Look at intake gaskets, PCV hose, brake booster line, the boot after the MAF.", "No smoke machine: with propane (unlit) around suspects, a rise in rpm or drop in trims marks the leak."],
    q: "Did you find a leak?", yes: "Leak found", no: "No leak",
    lik: { vacuum_leak: 0.9, pcv: 0.75, map_sensor: 0.15 }, base: 0.04,
  },
  maf_reading: {
    title: "Check MAF reading at warm idle",
    tool: "Scan tool (this app)", minutes: 3, live: "mafIdle",
    how: ["Warm idle, all loads off.", "Compare MAF g/s with the engine size. Then clean the sensor with MAF cleaner and re-check."],
    spec: "About 1 g/s per litre at warm idle (2.0 L ≈ 2–3 g/s). Far below = under-reporting MAF.",
    q: "Is the MAF reading low for this engine (or did cleaning fix it)?", yes: "Low / cleaning fixed it", no: "Normal",
    lik: { maf: 0.8, air_filter: 0.2 }, base: 0.08,
  },
  maf_high: {
    title: "Check MAF reading at warm idle",
    tool: "Scan tool (this app)", minutes: 3, live: "mafIdle",
    how: ["Warm idle, all loads off. Compare MAF g/s with the engine size."],
    spec: "About 1 g/s per litre at warm idle. Far above = over-reporting MAF (oil from a cotton filter, dirt).",
    q: "Is the MAF reading high for this engine?", yes: "High", no: "Normal",
    lik: { maf: 0.75 }, base: 0.06,
  },
  maf_unplug: {
    title: "Unplug the MAF and see how it runs",
    tool: "Hands", minutes: 3,
    how: ["Engine idling, unplug the MAF connector (the ECM switches to a backup calculation).", "Drive or rev gently."],
    q: "Does the engine run better with the MAF unplugged?", yes: "Runs better", no: "No change / worse",
    lik: { maf: 0.8 }, base: 0.07,
  },
  fuel_pressure: {
    title: "Fuel pressure test",
    tool: "Fuel pressure gauge (or rail pressure on the scan tool)", minutes: 20,
    how: ["Connect the gauge to the Schrader valve on the rail.", "Check at idle, while snapping the throttle, and while driving under load if possible.", "Turn off and watch the pressure hold for 5 minutes."],
    spec: "Meet the spec for this engine (port injection often 40–60 psi / 2.8–4.1 bar).",
    q: "Is pressure low, or does it drop under load?", yes: "Low / drops", no: "Meets spec",
    lik: { fuel_pump: 0.85, fuel_filter: 0.8, fuel_regulator: 0.4, injectors: 0.1 }, base: 0.05,
  },
  fuel_pressure_high: {
    title: "Fuel pressure and regulator check",
    tool: "Fuel pressure gauge", minutes: 20,
    how: ["Gauge on the rail, check at idle.", "If the regulator has a vacuum line, pull it: fuel in the hose = leaking diaphragm."],
    spec: "Above spec, or fuel in the regulator vacuum hose = regulator.",
    q: "Is pressure above spec, or is there fuel in the regulator hose?", yes: "Too high / fuel in hose", no: "Normal",
    lik: { fuel_regulator: 0.85, injectors: 0.15 }, base: 0.05,
  },
  leak_down: {
    title: "Fuel pressure leak-down after shut-off",
    tool: "Fuel pressure gauge", minutes: 10,
    how: ["Run the engine, shut off and watch the gauge for 10 minutes.", "Long crank or rough start after sitting is a hint."],
    q: "Does pressure drop quickly after shut-off?", yes: "Drops fast", no: "Holds",
    lik: { injectors: 0.8, fuel_regulator: 0.6, fuel_pump: 0.3 }, base: 0.06,
  },
  injector_balance: {
    title: "Injector balance / flow test",
    tool: "Scan tool bi-directional test, or stethoscope", minutes: 20,
    how: ["Run an injector balance test if the scan tool supports it.", "Otherwise listen to each injector with a stethoscope: all should click evenly."],
    q: "Does one or more injector flow low, leak, or not click?", yes: "Bad injector(s)", no: "All even",
    lik: { injectors: 0.8, injector_cyl: 0.8 }, base: 0.06,
  },
  exhaust_leak_check: {
    title: "Check for an exhaust leak before the O2 sensor",
    tool: "Ears, hands (cold engine), shop rag", minutes: 10,
    how: ["Cold start: listen for ticking at the manifold.", "Look for black soot at gaskets, cracked manifold, loose flex pipe.", "Briefly block the tailpipe with a rag (careful): a leak hisses."],
    q: "Did you find an exhaust leak?", yes: "Leak found", no: "No leak",
    lik: { exhaust_leak: 0.85 }, base: 0.05,
  },
  o2_response: {
    title: "Snap-throttle test on the upstream O2 sensor",
    tool: "Scan tool (this app)", minutes: 5, live: "o2Up",
    how: ["Warm engine at 2500 rpm: watch the sensor switch.", "Snap the throttle: it should go rich (high) at once, then lean (low) when you let go."],
    spec: "Switches 0.1–0.9 V several times in 10 s; responds within about 100 ms.",
    q: "Is the sensor slow, lazy or stuck?", yes: "Slow / stuck", no: "Responds fast",
    lik: { o2_up: 0.8, o2_sensor: 0.8, exhaust_leak: 0.3 }, base: 0.07,
  },
  air_filter_check: {
    title: "Check the air filter and intake",
    tool: "Hands", minutes: 3,
    how: ["Open the air box: filter clogged, wet, or a rag/leaves in the intake?"],
    q: "Is the air filter clogged or the intake restricted?", yes: "Restricted", no: "Clean",
    lik: { air_filter: 0.9 }, base: 0.04,
  },
  purge_pinch: {
    title: "Pinch the EVAP purge line and watch the trims",
    tool: "Hose pinch pliers, scan tool", minutes: 5, live: "trimsIdle",
    how: ["Warm idle: pinch the hose from the purge valve to the intake.", "Watch the short-term trim for 30 s."],
    q: "Do the trims return toward normal when pinched?", yes: "Trims improve", no: "No change",
    lik: { purge_valve: 0.9 }, base: 0.05,
  },
  ect_vs_ir: {
    title: "Compare coolant reading with an IR thermometer",
    tool: "IR thermometer, scan tool", minutes: 5, live: "coolantCold",
    how: ["Fully warm engine. Read coolant temperature in the app.", "Point the IR thermometer at the thermostat housing / sensor."],
    q: "Do they disagree by more than about 10 °C?", yes: "Disagree", no: "Match",
    lik: { ect_sensor: 0.85, wiring: 0.3 }, base: 0.06,
  },

  // ----- misfire
  misfire_spread: {
    title: "Watch the misfire counters per cylinder",
    tool: "Scan tool (this app, Mode 6 if supported)", minutes: 5,
    how: ["Check which cylinders count misfires at idle and under light load."],
    q: "Are misfires spread across several cylinders?", yes: "Several", no: "Mostly one",
    lik: { vacuum_leak: 0.8, fuel_pump: 0.8, maf: 0.7, egr_valve: 0.7, spark_plug: 0.6, ignition_coil: 0.2, injector_cyl: 0.1, compression: 0.4 }, base: 0.4,
  },
  plug_inspect: {
    title: "Pull and inspect the spark plug{cyl}",
    tool: "Plug socket, gap gauge", minutes: 15,
    how: ["Remove the plug: look for worn electrodes, cracked porcelain, oil or fuel fouling.", "Check gap against spec. Note the mileage of the plugs."],
    q: "Is the plug worn, cracked, fouled or gapped wrong?", yes: "Bad plug", no: "Plug looks fine",
    lik: { spark_plug: 0.85, compression: 0.35, injector_cyl: 0.25, ignition_coil: 0.15 }, base: 0.1,
  },
  coil_swap: {
    title: "Swap the coil{cyl} with a neighbour cylinder",
    tool: "Hand tools, scan tool", minutes: 15,
    how: ["Swap the coil with the next cylinder, note which went where.", "Clear codes, drive until the misfire returns.", "See which cylinder now misfires."],
    q: "Did the misfire move with the coil?", yes: "Moved with coil", no: "Stayed on the cylinder",
    lik: { ignition_coil: 0.92 }, base: 0.03,
  },
  injector_check: {
    title: "Check the injector{cyl}",
    tool: "Stethoscope, multimeter (noid light)", minutes: 15,
    how: ["Listen: it should click steadily at idle.", "Resistance is often 11–18 Ω (high-impedance). Compare with the others.", "Or swap with a neighbour and see if the misfire follows."],
    q: "Is the injector silent, out of spec, or does the misfire follow it?", yes: "Injector fault", no: "Injector OK",
    lik: { injector_cyl: 0.85, wiring: 0.3 }, base: 0.05,
  },
  compression_test: {
    title: "Compression test{cyl}",
    tool: "Compression gauge (leak-down tester if low)", minutes: 30,
    how: ["Disable fuel and ignition, remove plugs, throttle wide open.", "Crank 4–6 strokes per cylinder and record.", "If low: leak-down test to find valves, rings or head gasket."],
    spec: "All cylinders within 10–15 % of each other; usually above 120 psi.",
    q: "Is compression low on the misfiring cylinder?", yes: "Low", no: "Good",
    lik: { compression: 0.9, timing_chain: 0.5 }, base: 0.03,
  },
  egr_stuck_open: {
    title: "Check for an EGR valve stuck open",
    tool: "Hands, scan tool", minutes: 10,
    how: ["At idle, unplug or block the EGR (vacuum type: pinch the hose; electric: unplug).", "Some valves can be inspected for carbon holding them open."],
    q: "Does idle smooth out with the EGR blocked, or is it stuck open?", yes: "Stuck open", no: "No change",
    lik: { egr_valve: 0.85 }, base: 0.05,
  },

  // ----- catalyst
  other_engine_codes: {
    title: "Rule out engine faults first",
    tool: "Code list", minutes: 1, auto: "engineCodes",
    how: ["Misfire, fuel-trim or O2 codes mean the engine is damaging the converter. Fix those first."],
    q: "Are there misfire, fuel-trim or O2 codes as well?", yes: "Yes, other codes", no: "Only the catalyst code",
    lik: { engine_problem: 0.9, o2_up: 0.5, o2_down: 0.3 }, base: 0.1,
  },
  o2_down_mirror: {
    title: "Compare the downstream and upstream O2 sensors",
    tool: "Scan tool (this app)", minutes: 5, live: "o2Down",
    how: ["Warm engine at 2500 rpm for 2 minutes.", "Watch both sensors together."],
    spec: "Downstream should stay fairly steady (0.5–0.8 V). If it switches like the upstream one, the converter stores no oxygen.",
    q: "Does the downstream sensor switch like the upstream one?", yes: "Mirrors upstream", no: "Steady",
    lik: { catalyst: 0.85, exhaust_leak: 0.4, o2_down: 0.15, engine_problem: 0.5 }, base: 0.15,
  },
  o2_down_dead: {
    title: "Check the downstream sensor responds",
    tool: "Scan tool (this app), propane optional", minutes: 5, live: "o2Down",
    how: ["Snap the throttle a few times or add propane: the downstream reading should rise.", "Flat at about 0.1 V or 0.45 V that never moves = suspect sensor or wiring."],
    q: "Is the downstream sensor flat and not responding?", yes: "Flat / dead", no: "Responds",
    lik: { o2_down: 0.85, wiring: 0.4 }, base: 0.05,
  },
  cat_temp: {
    title: "Compare converter inlet and outlet temperature",
    tool: "IR thermometer", minutes: 5,
    how: ["After a 15-minute drive, measure just before and just after the converter."],
    spec: "Outlet usually 10 % or more hotter than the inlet.",
    q: "Is the outlet NOT hotter than the inlet?", yes: "Not hotter", no: "Outlet hotter",
    lik: { catalyst: 0.7 }, base: 0.2,
  },

  // ----- O2 sensor circuits
  o2_fuse: {
    title: "Check the O2 heater fuse and relay",
    tool: "Fuse puller, test light", minutes: 5,
    how: ["Find the O2 / emissions heater fuse in the fuse box.", "A shorted heater on one sensor can blow a fuse shared by all of them."],
    q: "Is the fuse blown or the relay dead?", yes: "Blown / dead", no: "Fuse OK",
    lik: { o2_heater_circuit: 0.85, o2_sensor: 0.3 }, base: 0.04,
  },
  o2_heater_ohms: {
    title: "Measure the O2 heater resistance",
    tool: "Multimeter", minutes: 10,
    how: ["Unplug the sensor. Measure across the two heater pins (usually the same-colour pair)."],
    spec: "Often 2–14 Ω (check spec). Open (OL) = failed heater.",
    q: "Is the heater open or out of spec?", yes: "Open / out of spec", no: "In spec",
    lik: { o2_sensor: 0.88 }, base: 0.04,
  },
  o2_heater_feed: {
    title: "Check 12 V feed and ground at the O2 heater",
    tool: "Test light or multimeter", minutes: 10,
    how: ["Key on: 12 V on the heater feed at the harness side.", "The ECM switches the ground: check it toggles with the engine running."],
    q: "Is the 12 V feed or the ground control missing?", yes: "Missing", no: "Both present",
    lik: { o2_heater_circuit: 0.85, ecm: 0.6, o2_sensor: 0.05 }, base: 0.05,
  },

  // ----- EVAP
  gas_cap_check: {
    title: "Check the fuel cap and filler neck",
    tool: "Eyes, cap tester (or a new cap)", minutes: 3,
    how: ["Is the cap missing, loose, cracked, or the seal flattened?", "Look at the filler neck lip for rust or dents."],
    q: "Is the cap or neck seal bad?", yes: "Bad seal", no: "Seals fine",
    lik: { gas_cap: 0.85, evap_hose: 0.1 }, base: 0.05,
  },
  evap_smoke: {
    title: "Smoke test the EVAP system",
    tool: "EVAP smoke machine", minutes: 20,
    how: ["Connect to the EVAP service port, close the vent valve (scan tool or 12 V).", "Look at the cap, filler neck, purge and vent hoses, canister."],
    q: "Did smoke show a leak?", yes: "Leak found", no: "No leak",
    lik: { evap_hose: 0.85, gas_cap: 0.6, vent_valve: 0.4, purge_valve: 0.35 }, base: 0.05,
  },
  purge_stuck: {
    title: "Check whether the purge valve is stuck open",
    tool: "Hand vacuum pump or fingertip", minutes: 5,
    how: ["Engine idling, purge not commanded: disconnect the canister side of the purge valve.", "There should be no vacuum. With a hand pump, the valve should hold vacuum when unpowered."],
    q: "Is there vacuum through the purge valve when it should be closed?", yes: "Leaks through", no: "Seals",
    lik: { purge_valve: 0.88 }, base: 0.04,
  },
  vent_seal: {
    title: "Command the vent valve closed",
    tool: "Scan tool bi-directional, or 12 V jumper", minutes: 10,
    how: ["Command (or power) the vent valve: it should click and seal.", "Check its filter for dirt, spiders or water."],
    q: "Does the vent valve fail to click or seal?", yes: "Does not seal", no: "Works",
    lik: { vent_valve: 0.88 }, base: 0.04,
  },

  // ----- coolant
  coolant_level: {
    title: "Check coolant level and air pockets",
    tool: "Eyes (engine cold)", minutes: 3,
    how: ["Engine cold: check the reservoir and the radiator.", "Low coolant can leave the sensor in air and read cold."],
    q: "Is coolant low or is there air in the system?", yes: "Low / air", no: "Full",
    lik: { coolant_low: 0.9, thermostat: 0.1 }, base: 0.05,
  },
  warmup_watch: {
    title: "Watch the engine warm up",
    tool: "Scan tool (this app)", minutes: 15, live: "coolantWarm",
    how: ["From cold, idle or drive gently for 15 minutes and watch coolant temperature."],
    spec: "Should reach 80–90 °C within about 10–15 minutes and stay there.",
    q: "Does it stay below about 75 °C after 15 minutes?", yes: "Stays cold", no: "Warms up normally",
    lik: { thermostat: 0.85, ect_sensor: 0.35, coolant_low: 0.4 }, base: 0.05,
  },
  upper_hose: {
    title: "Feel the upper radiator hose while warming up",
    tool: "Hand (careful)", minutes: 10,
    how: ["From cold, the upper hose should stay cool until the engine is warm, then get hot quickly."],
    q: "Does the upper hose get warm early, before the engine is up to temperature?", yes: "Warm early", no: "Stays cool, then hot",
    lik: { thermostat: 0.85 }, base: 0.08,
  },

  // ----- EGR
  egr_command: {
    title: "Open the EGR at idle and watch the engine",
    tool: "Scan tool bi-directional, or hand vacuum pump", minutes: 10,
    how: ["Warm idle: command the EGR open (or apply vacuum to a vacuum-type valve).", "The idle should stumble or nearly stall: that proves the valve and passages flow."],
    q: "Does the engine stumble when the EGR is opened?", yes: "Stumbles", no: "No change",
    lik: { egr_sensor: 0.8, wiring: 0.6, egr_valve: 0.15, egr_passages: 0.1 }, base: 0.4,
  },
  egr_carbon: {
    title: "Remove the EGR valve and inspect the passages",
    tool: "Hand tools, scraper, gasket", minutes: 45,
    how: ["Remove the valve: check the pintle for carbon and the port for blockage."],
    q: "Are the passages or the valve blocked with carbon?", yes: "Blocked", no: "Clear",
    lik: { egr_passages: 0.88, egr_valve: 0.5 }, base: 0.06,
  },
  egr_sensor_check: {
    title: "Check the EGR position / pressure sensor reading",
    tool: "Scan tool (Commanded EGR / EGR Error), multimeter", minutes: 10,
    how: ["Compare commanded EGR with the actual position or pressure reading.", "Check its vacuum hoses (DPFE type) for cracks or swapped lines."],
    q: "Does the sensor reading not follow the command, or are its hoses bad?", yes: "Doesn't follow", no: "Follows",
    lik: { egr_sensor: 0.85, egr_valve: 0.3, wiring: 0.3 }, base: 0.05,
  },

  // ----- timing / VVT
  oil_check: {
    title: "Check oil level and condition",
    tool: "Dipstick", minutes: 2,
    how: ["Engine off on level ground. Check level, sludge, and that the viscosity matches the spec (VVT is sensitive to it)."],
    q: "Is the oil low, sludgy or the wrong grade?", yes: "Low / bad", no: "Good",
    lik: { oil_low: 0.9, vvt_solenoid: 0.3, timing_chain: 0.3 }, base: 0.08,
  },
  vvt_command: {
    title: "Test the VVT oil control solenoid",
    tool: "Scan tool bi-directional, or 12 V jumper; multimeter", minutes: 15,
    how: ["Command the solenoid (or briefly apply 12 V): it should click.", "Resistance often 6–13 Ω. Remove and check its screen for debris.", "With the engine running, cam angle desired vs actual should match."],
    q: "Does the solenoid not respond, read out of spec, or have a clogged screen?", yes: "Faulty", no: "Works",
    lik: { vvt_solenoid: 0.85, wiring: 0.3, oil_low: 0.3 }, base: 0.06,
  },
  timing_check: {
    title: "Check cam-to-crank timing",
    tool: "Scope (cam + crank), or timing marks", minutes: 60,
    how: ["Listen for chain rattle at cold start.", "Scope cam and crank signals and compare with a known-good pattern, or check the timing marks.", "Some scan tools show cam/crank correlation values."],
    q: "Is the timing off, or the chain slack / rattling?", yes: "Timing off", no: "Timing correct",
    lik: { timing_chain: 0.88, reluctor: 0.4 }, base: 0.04,
  },

  // ----- throttle / idle
  throttle_clean: {
    title: "Inspect and clean the throttle body",
    tool: "Throttle cleaner, rag", minutes: 15,
    how: ["Remove the intake boot. Look for a carbon ring behind the plate.", "Clean (key off; on electronic throttles don't force the plate). Then run an idle relearn."],
    q: "Was it carboned up, and did cleaning + relearn help?", yes: "Dirty / helped", no: "Clean / no change",
    lik: { throttle_body: 0.75, idle_relearn: 0.6 }, base: 0.1,
  },
  tps_sweep: {
    title: "Sweep the throttle / pedal and watch the reading",
    tool: "Scan tool (this app)", minutes: 5, live: "throttle",
    how: ["Key on, engine off. Press the pedal slowly from rest to floor.", "Watch both throttle position readings if available."],
    q: "Does the reading jump, drop out, or do the two sensors disagree?", yes: "Glitches", no: "Smooth",
    lik: { tps: 0.85, throttle_body: 0.5, wiring: 0.5 }, base: 0.05,
  },
  idle_relearn_test: {
    title: "Run an idle / throttle relearn",
    tool: "Scan tool or manual procedure", minutes: 10,
    how: ["Follow the procedure for this car (often key on 30 s, then idle 10 min with loads off)."],
    q: "Did the relearn fix the idle?", yes: "Fixed", no: "No change",
    lik: { idle_relearn: 0.9, throttle_body: 0.2 }, base: 0.04,
  },

  // ----- knock
  knock_torque: {
    title: "Check knock sensor mounting and wiring",
    tool: "Torque wrench, eyes", minutes: 20,
    how: ["Many knock sensors sit under the intake: check the harness for oil soak or breaks.", "Sensor must be torqued to spec (often about 15–20 ft-lb) on a clean surface."],
    q: "Is the sensor loose or its wiring damaged?", yes: "Loose / damaged", no: "Good",
    lik: { wiring: 0.75, knock_sensor: 0.3 }, base: 0.05,
  },
  knock_tap: {
    title: "Tap test the knock sensor",
    tool: "Small hammer, scope or scan tool knock retard", minutes: 10,
    how: ["Idle: tap the block near the sensor and watch knock retard or the scope signal."],
    q: "Does the sensor NOT respond to tapping?", yes: "No response", no: "Responds",
    lik: { knock_sensor: 0.85, wiring: 0.5 }, base: 0.06,
  },
  knock_noise: {
    title: "Listen for real knock or a loose part",
    tool: "Stethoscope, road test", minutes: 15,
    how: ["Road test under load: pinging? Wrong fuel grade? Loose heat shield or bracket near the sensor?"],
    q: "Is there real pinging or a loose part rattling?", yes: "Yes", no: "No",
    lik: { real_knock: 0.88 }, base: 0.05,
  },

  // ----- charging / power
  charging_live: {
    title: "Check charging voltage with the engine running",
    tool: "Scan tool (this app) or multimeter", minutes: 3, live: "chargingVoltage",
    how: ["Engine running, turn on headlights and blower. Read the voltage."],
    spec: "13.5–14.7 V running.",
    q: "Is running voltage outside 13.2–14.8 V?", yes: "Out of range", no: "Normal",
    lik: { alternator: 0.85, battery_cables: 0.5, battery: 0.2, module_power: 0.2 }, base: 0.06,
  },
  battery_test: {
    title: "Load / conductance test the battery",
    tool: "Battery tester", minutes: 5,
    how: ["Charge if below 12.4 V, then run a load or conductance test."],
    q: "Does the battery fail the test?", yes: "Fails", no: "Passes",
    lik: { battery: 0.9 }, base: 0.06,
  },
  voltage_drop: {
    title: "Voltage-drop test the battery cables and grounds",
    tool: "Multimeter", minutes: 10,
    how: ["While cranking and while running with loads on, measure across each cable end to end.", "Include engine-to-body and body-to-battery grounds."],
    spec: "Less than 0.3 V drop on each cable (0.1 V on grounds).",
    q: "Is any drop above spec, or a terminal corroded / loose?", yes: "Too much drop", no: "All good",
    lik: { battery_cables: 0.88, module_power: 0.4 }, base: 0.05,
  },

  // ----- network
  can_resistance: {
    title: "Measure CAN bus resistance at the OBD port",
    tool: "Multimeter", minutes: 5,
    how: ["Battery disconnected (or key off and wait). Measure between OBD pins 6 and 14."],
    spec: "About 60 Ω (two 120 Ω terminators). 120 Ω = one end open. Near 0 Ω = shorted.",
    q: "Is it NOT about 60 Ω?", yes: "Out of spec", no: "About 60 Ω",
    lik: { can_wiring: 0.85, module: 0.25 }, base: 0.05,
  },
  module_fuses: {
    title: "Check power and ground at the module that is not talking",
    tool: "Wiring diagram, test light", minutes: 15,
    how: ["Find the module named in the code. Check its fuses and ground points."],
    q: "Is a fuse blown or a power / ground missing?", yes: "Missing", no: "All present",
    lik: { module_power: 0.88 }, base: 0.04,
  },
  aftermarket_check: {
    title: "Look for aftermarket devices on the bus",
    tool: "Eyes", minutes: 10,
    how: ["Remote start, alarm, stereo interface, tracker spliced into the harness or the OBD port?", "Unplug it and clear codes."],
    q: "Is there one, and do the codes stop without it?", yes: "Yes", no: "None / no change",
    lik: { aftermarket: 0.9 }, base: 0.04,
  },
  module_comm: {
    title: "Confirm the module itself is dead",
    tool: "Scan tool, wiring diagram", minutes: 15,
    how: ["With good power, ground and bus wiring, the module still does not respond to a direct request."],
    q: "Does the module still not respond with power, ground and bus all good?", yes: "Still dead", no: "Responds",
    lik: { module: 0.85 }, base: 0.05,
  },

  // ----- ABS
  wss_inspect: {
    title: "Inspect the wheel speed sensor and tone ring",
    tool: "Jack, flashlight", minutes: 20,
    how: ["Wheel off: check sensor tip for metal debris, wiring along the strut, connector.", "Turn the hub: tone ring cracked, rusted, or missing teeth?"],
    q: "Is the sensor damaged, dirty, or the tone ring bad?", yes: "Problem found", no: "Looks good",
    lik: { wheel_speed_sensor: 0.6, reluctor: 0.7, wiring: 0.5 }, base: 0.05,
  },

  // ----- MAP
  map_live: {
    title: "Check the MAP reading (key on, then idle)",
    tool: "Scan tool (this app)", minutes: 3, live: "mapCheck",
    how: ["Key on, engine off: compare with barometric pressure.", "Warm idle: should drop to about 25–40 kPa."],
    q: "Is the MAP reading out of spec?", yes: "Out of spec", no: "Normal",
    lik: { map_sensor: 0.75, vacuum_leak: 0.4, wiring: 0.3 }, base: 0.06,
  },
};

// ---------------------------------------------------------------- symptoms

export const SYMPTOMS = {
  rough_idle: { label: "Rough idle", boost: { vacuum_leak: 1.5, ignition_coil: 1.3, spark_plug: 1.3, throttle_body: 1.4, idle_relearn: 1.3, egr_valve: 1.3 } },
  hesitation: { label: "Hesitation", boost: { fuel_pump: 1.5, fuel_filter: 1.4, maf: 1.4, ignition_coil: 1.3, tps: 1.3 } },
  hard_start: { label: "Hard start", boost: { fuel_pump: 1.4, fuel_regulator: 1.4, injectors: 1.3, crank_sensor: 1.5, battery: 1.4, ect_sensor: 1.3 } },
  stalls: { label: "Stalls", boost: { throttle_body: 1.4, idle_relearn: 1.4, crank_sensor: 1.4, maf: 1.3, vacuum_leak: 1.2, egr_valve: 1.3 } },
  hissing: { label: "Hissing noise", boost: { vacuum_leak: 2, pcv: 1.6 } },
  fuel_smell: { label: "Fuel smell", boost: { gas_cap: 1.4, evap_hose: 1.5, injectors: 1.4, fuel_regulator: 1.5, purge_valve: 1.2 } },
  rotten_egg: { label: "Rotten-egg smell", boost: { catalyst: 1.5, engine_problem: 1.4, fuel_regulator: 1.2 } },
  rattle_start: { label: "Rattle at cold start", boost: { timing_chain: 2, oil_low: 1.4, vvt_solenoid: 1.3 } },
  poor_mpg: { label: "Poor fuel economy", boost: { thermostat: 1.4, ect_sensor: 1.3, o2_up: 1.3, injectors: 1.2, fuel_regulator: 1.2 } },
  flashing_cel: { label: "Flashing check-engine light", boost: { ignition_coil: 1.4, spark_plug: 1.3, injector_cyl: 1.2, compression: 1.2 } },
  dim_lights: { label: "Dim lights / battery light", boost: { alternator: 1.6, battery_cables: 1.4, battery: 1.3 } },
};

// ---------------------------------------------------------------- families

const inRange = (code, from, to) => {
  const m = /^([PCBU])([0-9A-F]{4})$/i.exec(code || "");
  if (!m) return false;
  const n = parseInt(m[2], 16);
  return m[1].toUpperCase() === from[0] && n >= parseInt(from.slice(1), 16) && n <= parseInt(to.slice(1), 16);
};
const any = (code, ...ranges) => ranges.some((r) => (Array.isArray(r) ? inRange(code, r[0], r[1]) : code === r));

const CIRCUIT_FAULTS = ["open", "shortGround", "shortBattery", "low", "high", "intermittent", "circuit", "noSignal", "range"];

const PREP_GENERIC = [
  "Write down all codes and the freeze-frame data before clearing anything.",
  "Look up technical service bulletins (TSBs) and known fixes for this car and code.",
  "Quick visual check: disconnected hoses, damaged wiring, signs of recent work or rodents.",
];

export const FAMILIES = [
  {
    id: "lean",
    label: "Running lean",
    match: (c, i) => any(c, "P0171", "P0174") || i.fault === "lean",
    parts: { vacuum_leak: 0.34, maf: 0.22, fuel_pump: 0.13, fuel_filter: 0.05, injectors: 0.08, pcv: 0.07, exhaust_leak: 0.06, o2_up: 0.05 },
    tests: ["trims_idle_rpm", "smoke_intake", "maf_reading", "fuel_pressure", "exhaust_leak_check", "injector_balance", "o2_response"],
    prep: ["Engine at normal operating temperature."],
    warnings: [
      "Do not replace the O2 sensor for a lean code: it is reporting the lean mixture, it is rarely the cause.",
      "Both banks lean (P0171 + P0174) points to something shared: air leak, MAF or fuel pressure, not one injector.",
      "A cracked intake boot between the MAF and throttle lets in unmeasured air and is easy to miss.",
    ],
    verify: ["Clear codes and reset fuel trims.", "Idle 10 minutes, then drive 20 minutes: total trim within ±10 % at idle and cruise."],
  },
  {
    id: "rich",
    label: "Running rich",
    match: (c, i) => any(c, "P0172", "P0175") || i.fault === "rich",
    parts: { fuel_regulator: 0.18, injectors: 0.18, maf: 0.16, purge_valve: 0.14, ect_sensor: 0.12, o2_up: 0.1, air_filter: 0.07, thermostat: 0.05 },
    tests: ["air_filter_check", "ect_vs_ir", "purge_pinch", "maf_high", "fuel_pressure_high", "leak_down", "o2_response"],
    prep: ["Engine at normal operating temperature."],
    warnings: [
      "A coolant sensor that reads cold makes the ECM add fuel: check its reading before touching the fuel system.",
      "Confirm an O2 sensor is actually wrong (snap or propane test) before replacing it for a rich code.",
    ],
    verify: ["Clear codes and reset trims, drive 20 minutes: trims within ±10 %, no black smoke or fuel smell."],
  },
  {
    id: "misfire_cyl",
    label: "Single-cylinder misfire",
    match: (c, i) => i.component === "misfire" && Boolean(i.cylinder),
    parts: { ignition_coil: 0.33, spark_plug: 0.3, injector_cyl: 0.15, compression: 0.08, wiring: 0.06, vacuum_leak: 0.05 },
    tests: ["coil_swap", "plug_inspect", "injector_check", "compression_test"],
    prep: ["Note mileage of the plugs and coils.", "Check misfire counters so you can compare after each step."],
    warnings: [
      "Don't buy a full set of coils: a 10-minute swap test shows which one is bad.",
      "A flashing check-engine light means unburned fuel is overheating the catalytic converter. Avoid driving under load.",
      "If the plug is oil-fouled, find the oil source (valve cover / tube seal, rings) before replacing parts.",
    ],
    verify: ["Clear codes, drive under the freeze-frame conditions, misfire counter for that cylinder stays at 0."],
  },
  {
    id: "misfire_random",
    label: "Random / multiple misfire",
    match: (c, i) => c === "P0300" || (i.component === "misfire" && !i.cylinder),
    parts: { vacuum_leak: 0.22, spark_plug: 0.2, fuel_pump: 0.14, maf: 0.1, ignition_coil: 0.1, egr_valve: 0.08, injectors: 0.08, compression: 0.05, timing_chain: 0.03 },
    tests: ["misfire_spread", "trims_idle_rpm", "plug_inspect", "smoke_intake", "fuel_pressure", "egr_stuck_open", "maf_reading", "compression_test"],
    prep: ["Check fuel quality and level (very low tank can starve the pump)."],
    warnings: [
      "Random misfire is usually something shared by all cylinders: air, fuel, or worn plugs. Don't start with a single coil.",
      "A flashing check-engine light means the catalytic converter is being damaged.",
    ],
    verify: ["Clear codes, drive 20 minutes including the freeze-frame conditions, misfire counters stay near 0."],
  },
  {
    id: "catalyst",
    label: "Catalyst efficiency",
    match: (c, i) => i.component === "catalyst",
    parts: { catalyst: 0.42, engine_problem: 0.16, exhaust_leak: 0.15, o2_down: 0.15, o2_up: 0.07 },
    tests: ["other_engine_codes", "exhaust_leak_check", "o2_down_dead", "o2_down_mirror", "cat_temp"],
    prep: ["Engine fully warm (15-minute drive)."],
    warnings: [
      "Never replace the converter before fixing misfires or rich running, or the new one will fail too.",
      "An exhaust leak near the downstream sensor can fake a bad converter.",
      "Cheap aftermarket converters often set P0420 again on some cars: use an OEM or approved one.",
    ],
    verify: ["Clear codes, complete a drive cycle, check the catalyst readiness monitor shows Complete with no code."],
  },
  {
    id: "o2_circuit",
    label: "O2 sensor circuit / heater",
    match: (c, i) => i.component === "o2" && !["lean", "rich"].includes(i.fault),
    parts: { o2_sensor: 0.42, o2_heater_circuit: 0.26, wiring: 0.16, exhaust_leak: 0.1, ecm: 0.03 },
    tests: ["o2_fuse", "visual_wiring", "o2_heater_ohms", "o2_heater_feed", "o2_response"],
    warnings: [
      "Check the fuse first: one shorted heater can blow a fuse shared by all O2 sensors and set several codes.",
      "Wires routed near the exhaust melt: inspect before replacing the sensor.",
    ],
    verify: ["Clear codes, warm the engine: O2 readings switch normally and the O2 heater monitor completes."],
  },
  {
    id: "evap",
    label: "EVAP leak / flow",
    match: (c, i) => i.component === "evap",
    parts: { gas_cap: 0.3, purge_valve: 0.2, vent_valve: 0.18, evap_hose: 0.22, sensor: 0.05 },
    tests: ["gas_cap_check", "purge_stuck", "vent_seal", "evap_smoke"],
    warnings: [
      "Start with the $20 cap: for large-leak codes (P0455 / P0457) it is the most common fix.",
      "A purge valve stuck open can also cause hard starting right after refuelling.",
    ],
    verify: ["Clear codes. The EVAP monitor needs a cold soak (often overnight) and a 1/4–3/4 tank to run. Re-check in 1–2 days."],
  },
  {
    id: "coolant",
    label: "Coolant temperature / thermostat",
    match: (c, i) => any(c, "P0125", "P0126", "P0128") || (i.component === "ect" && !CIRCUIT_FAULTS.slice(0, 7).includes(i.fault)),
    parts: { thermostat: 0.45, ect_sensor: 0.22, coolant_low: 0.16, wiring: 0.07 },
    tests: ["coolant_level", "warmup_watch", "upper_hose", "ect_vs_ir"],
    warnings: ["P0128 is almost always a thermostat stuck open, but check coolant level first. It's free."],
    verify: ["Clear codes, cold start, coolant reaches 85–100 °C within about 15 minutes."],
  },
  {
    id: "egr",
    label: "EGR flow",
    match: (c, i) => i.component === "egr",
    parts: { egr_valve: 0.3, egr_passages: 0.3, egr_sensor: 0.18, wiring: 0.12 },
    tests: ["egr_command", "egr_sensor_check", "egr_carbon", "visual_wiring"],
    warnings: ["Insufficient-flow codes are often carbon in the passages, not the valve: a new valve on a blocked port changes nothing."],
    verify: ["Clear codes, road test: EGR monitor completes and commanded vs actual EGR match."],
  },
  {
    id: "timing",
    label: "Cam / crank timing or VVT",
    match: (c, i) => any(c, ["P0010", "P0025"], "P0008", "P0009") || (["cam", "crank"].includes(i.component) && ["timing", "correlation", "range"].includes(i.fault)),
    parts: { oil_low: 0.18, vvt_solenoid: 0.26, timing_chain: 0.2, cam_sensor: 0.13, crank_sensor: 0.08, reluctor: 0.05, wiring: 0.1 },
    tests: ["oil_check", "vvt_command", "visual_wiring", "signal_check", "timing_check"],
    warnings: [
      "Check oil level and grade before anything else: VVT systems misbehave on low or wrong oil.",
      "If the chain rattles at start-up, don't keep throwing sensors at a correlation code.",
    ],
    verify: ["Clear codes, idle and drive 15 minutes: cam angle desired vs actual match, code doesn't return."],
  },
  {
    id: "throttle",
    label: "Throttle / idle control",
    match: (c, i) => i.component === "tps" || i.component === "idle",
    parts: { throttle_body: 0.3, tps: 0.2, idle_relearn: 0.15, vacuum_leak: 0.12, wiring: 0.18 },
    tests: ["throttle_clean", "tps_sweep", "idle_relearn_test", "visual_wiring", "smoke_intake"],
    warnings: ["Clean the throttle body and run a relearn before buying one. On electronic throttles, never force the plate with the key on."],
    verify: ["Clear codes, idle relearn, idle steady at spec with A/C on and off."],
  },
  {
    id: "knock",
    label: "Knock sensor",
    match: (c, i) => i.component === "knock",
    parts: { knock_sensor: 0.38, wiring: 0.36, real_knock: 0.12, ecm: 0.03 },
    tests: ["knock_torque", "knock_tap", "knock_noise"],
    warnings: ["Knock sensors are often buried under the intake: check the harness and connector (often oil-soaked) before the big job."],
    verify: ["Clear codes, road test under load: no code, timing advance normal."],
  },
  {
    id: "charging",
    label: "System voltage / charging",
    match: (c, i) => i.component === "voltage",
    parts: { alternator: 0.32, battery: 0.28, battery_cables: 0.26, module_power: 0.08 },
    tests: ["charging_live", "battery_test", "voltage_drop"],
    warnings: ["Test the battery before replacing the alternator: a bad battery can overload a good alternator."],
    verify: ["Clear codes, running voltage 13.5–14.7 V with loads on."],
  },
  {
    id: "network",
    label: "Module communication",
    match: (c, i) => i.component === "network" || c.startsWith("U"),
    parts: { can_wiring: 0.3, module_power: 0.3, module: 0.12, battery: 0.12, aftermarket: 0.1 },
    tests: ["battery_test", "module_fuses", "aftermarket_check", "can_resistance", "module_comm"],
    warnings: ["Low battery voltage causes many U-codes at once. Test the battery before suspecting modules.", "Replacing a module usually needs programming. Rule out power, ground and wiring first."],
    verify: ["Clear codes, key cycle 3 times and drive: all modules respond, no U-codes."],
  },
  {
    id: "map",
    label: "MAP / barometric sensor",
    match: (c, i) => i.component === "map",
    parts: { map_sensor: 0.38, vacuum_leak: 0.2, wiring: 0.25, ecm: 0.03 },
    tests: ["map_live", "visual_wiring", "smoke_intake", "ref_ground"],
    warnings: ["Check the MAP vacuum hose. A cracked or soft hose gives the same reading as a bad sensor."],
    verify: ["Clear codes, MAP reads barometric with the key on and 25–40 kPa at warm idle."],
  },
  {
    id: "maf_circuit",
    label: "MAF sensor",
    match: (c, i) => i.component === "maf",
    parts: { maf: 0.4, vacuum_leak: 0.15, wiring: 0.25, air_filter: 0.05, ecm: 0.03 },
    tests: ["maf_reading", "maf_unplug", "visual_wiring", "smoke_intake", "ref_ground"],
    warnings: ["Clean the MAF with MAF cleaner (never touch the wire) before replacing it."],
    verify: ["Clear codes, MAF reads about 1 g/s per litre at idle and rises smoothly with rpm."],
  },
  {
    id: "abs",
    label: "ABS / wheel speed",
    match: (c, i) => i.component === "abs" && /wheel speed|sensor/i.test(i.description || ""),
    parts: { wheel_speed_sensor: 0.4, wiring: 0.3, reluctor: 0.18, module: 0.06 },
    tests: ["wss_inspect", "wiggle", "signal_check"],
    warnings: ["Metal debris on the sensor tip or a rusted tone ring is common: inspect before replacing the sensor."],
    verify: ["Clear codes, drive over 25 km/h and turn both ways: ABS light stays off."],
  },
];

// Fallback for every other code: a structured circuit diagnosis.
export const CIRCUIT_FAMILY = {
  id: "circuit",
  label: "Circuit diagnosis",
  parts: { wiring: 0.42, sensor: 0.4, module_power: 0.1, ecm: 0.04 },
  tests: ["visual_wiring", "wiggle", "ref_ground", "signal_check"],
  warnings: [
    "Most circuit codes are wiring and connectors. Prove the wiring before replacing the part.",
    "A new part on a bad connector sets the same code again.",
  ],
  verify: ["Clear codes and reproduce the freeze-frame conditions. The code does not return."],
};

export const PREP = PREP_GENERIC;

export const VERIFY_GENERIC = [
  "Re-scan for codes and check the related readiness monitors.",
  "Record what was replaced and the readings before and after for the customer.",
];

/** Extra warning for systems where wrong handling is dangerous. */
export const SAFETY = {
  airbag: "Airbag system: disconnect the battery and wait at least 10 minutes before touching any SRS connector. Never probe airbag modules with a test light.",
  abs: "Brake system: confirm brakes work normally before road testing.",
  fuelPump: "Fuel system under pressure: relieve pressure, have an extinguisher nearby, no sparks.",
};
