//! Explicit one-shot native J2534 diagnostics from Connection Settings.
use serde::Serialize;

#[tauri::command]
pub fn j2534_discover() -> Result<serde_json::Value, String> {
    #[cfg(target_os = "linux")]
    { serde_json::to_value(obdium::j2534::discover()).map_err(|e| e.to_string()) }
    #[cfg(not(target_os = "linux"))]
    { Ok(serde_json::json!([])) }
}

#[derive(Serialize)]
pub struct ProbeReport {
    ok: bool,
    lines: Vec<String>,
    error: Option<String>,
}

#[tauri::command]
pub async fn j2534_probe(library: String, can_baud: Option<u32>, obd_check: Option<bool>, wait_seconds: Option<u64>, native_iso: Option<bool>) -> Result<ProbeReport, String> {
    #[cfg(target_os = "linux")]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let _gate = super::ADAPTER_GATE.try_lock()
                .map_err(|_| "Adapter scan or connection is busy; retry when finished".to_string())?;
            if super::ACTIVE_OBD.lock().map_err(|e| e.to_string())?.is_some() {
                return Err("Disconnect the current OBDium session first".into());
            }
            let driver = obdium::j2534::discover().into_iter()
                .find(|d| d.library == std::path::Path::new(&library))
                .ok_or("Selected driver is no longer installed")?;
            let obd_check = obd_check.unwrap_or(false);
            let native_iso = native_iso.unwrap_or(false);
            if native_iso && !driver.iso15765 { return Err("Driver does not advertise ISO15765".into()); }
            if !native_iso && (can_baud.is_some() || obd_check) && !driver.can {
                return Err("The selected descriptor does not advertise CAN support".into());
            }
            let mut lines = Vec::new();
            let can_baud = if obd_check || native_iso { Some(500000) } else { can_baud };
            let wait = wait_seconds.unwrap_or(if can_baud.is_some() { obdium::j2534::probe::DEFAULT_CAN_WAIT } else { 0 });
            let result = if native_iso {
                obdium::j2534::probe::iso15765_check(&driver.library, wait, &mut |line| lines.push(line))
            } else {
                obdium::j2534::probe::probe_with_wait(&driver.library, true, can_baud, obd_check, wait, &mut |line| lines.push(line))
            };
            Ok(ProbeReport { ok: result.is_ok(), lines, error: result.err() })
        }).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (library, can_baud, obd_check, wait_seconds, native_iso);
        Err("Native J2534 probing is currently Linux-only".into())
    }
}
