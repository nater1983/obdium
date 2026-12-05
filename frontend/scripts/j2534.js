const { invoke } = window.__TAURI__.core;
const panel = document.getElementById("j2534-settings");
const select = document.getElementById("j2534-driver");
const refresh = document.getElementById("j2534-refresh");
const probe = document.getElementById("j2534-probe");
const can = document.getElementById("j2534-can");
const obd = document.getElementById("j2534-obd");
const iso = document.getElementById("j2534-iso");
const output = document.getElementById("j2534-result");
const wait = document.getElementById("j2534-wait");
const path = document.getElementById("j2534-driver-path");
let drivers = [];
let busy = false;

function update() {
  const driver = drivers[select.selectedIndex];
  path.textContent = driver?.library || "No native J2534 driver found";
  probe.disabled = busy || !driver;
  can.disabled = busy || !driver?.can;
  obd.disabled = busy || !driver?.can;
  iso.disabled = busy || !driver?.iso15765;
  refresh.disabled = busy;
  select.disabled = busy;
  wait.disabled = busy;
}

async function discover() {
  if (busy) return;
  busy = true;
  update();
  try {
    drivers = await invoke("j2534_discover");
    select.replaceChildren();
    for (const driver of drivers) {
      const option = document.createElement("option");
      option.textContent = [driver.name, driver.vendor].filter(Boolean).join(" — ");
      select.append(option);
    }
    panel.hidden = !drivers.length && !navigator.userAgent.includes("Linux");
    output.textContent = drivers.length ? "Select a trusted installed driver." : "No J2534 descriptors found.";
  } catch (err) {
    drivers = [];
    select.replaceChildren();
    panel.hidden = !navigator.userAgent.includes("Linux");
    output.textContent = String(err);
  } finally {
    busy = false;
    update();
  }
}

async function run(canBaud, obdCheck = false, nativeIso = false) {
  const driver = drivers[select.selectedIndex];
  if (busy || !driver) return;
  busy = true;
  update();
  const waitSeconds = Number(wait.value);
  output.textContent = "Testing " + driver.name + " (keeping port open for " + waitSeconds + " seconds)…";
  try {
    const report = await invoke("j2534_probe", { library: driver.library, canBaud, obdCheck, waitSeconds, nativeIso });
    output.textContent = [...report.lines, report.ok ? "PASS" : "FAIL: " + report.error].join("\n");
  } catch (err) {
    output.textContent = "FAIL: " + String(err);
  } finally {
    busy = false;
    update();
  }
}
select.addEventListener("change", update);
refresh.addEventListener("click", discover);
probe.addEventListener("click", () => run(null));
can.addEventListener("click", () => run(500000));
obd.addEventListener("click", () => run(null, true));
iso.addEventListener("click", () => run(null, true, true));
discover();
