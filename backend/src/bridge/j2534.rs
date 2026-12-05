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
pub async fn j2534_probe(library: String, can_baud: Option<u32>, obd_check: Option<bool>) -> Result<ProbeReport, String> {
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
            if (can_baud.is_some() || obd_check) && !driver.can {
                return Err("The selected descriptor does not advertise CAN support".into());
            }
            let mut lines = Vec::new();
            let result = if obd_check {
                obdium::j2534::probe::obd_check(&driver.library, &mut |line| lines.push(line))
            } else {
                obdium::j2534::probe::probe(&driver.library, true, can_baud, &mut |line| lines.push(line))
            };
            Ok(ProbeReport { ok: result.is_ok(), lines, error: result.err() })
        }).await.map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (library, can_baud, obd_check);
        Err("Native J2534 probing is currently Linux-only".into())
    }
}
