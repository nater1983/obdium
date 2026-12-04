//! Explicit, read-only throttle diagnostics. No relearn command is exposed.
use super::ACTIVE_OBD;
use obdium::service::throttle::live::Snapshot;
use std::sync::Arc;

#[tauri::command]
pub async fn throttle_scan_live(confirmed: bool) -> Result<Snapshot, String> {
    if !confirmed { return Err("Confirm the vehicle is safely parked before scanning".into()); }
    tokio::task::spawn_blocking(|| {
        let obd = ACTIVE_OBD.lock().map_err(|e| e.to_string())?.clone()
            .ok_or("No active connection")?;
        let result = obdium::diagnostics::transport::scan_throttle(obd.as_ref());
        let active = ACTIVE_OBD.lock().map_err(|e| e.to_string())?;
        if !active.as_ref().is_some_and(|current| Arc::ptr_eq(current, &obd)) {
            return Err("Connection changed during throttle scan".into());
        }
        result
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn throttle_inspect_pcm(confirmed: bool) -> Result<obdium::service::throttle::identity::Report, String> {
    if !confirmed { return Err("Confirm the vehicle is safely parked before scanning".into()); }
    tokio::task::spawn_blocking(|| {
        let obd = ACTIVE_OBD.lock().map_err(|e| e.to_string())?.clone()
            .ok_or("No active connection")?;
        let mut report = obdium::diagnostics::transport::throttle::inspect_pcm(obd.as_ref())?;
        let active = ACTIVE_OBD.lock().map_err(|e| e.to_string())?;
        if !active.as_ref().is_some_and(|current| Arc::ptr_eq(current, &obd)) {
            // Preserve the historical transcript, not live authorization.
            report.reconnect_required = true;
            if report.error.is_none() {
                report.error = Some("Connection changed during PCM scan".into());
            }
        }
        Ok(report)
    }).await.map_err(|e| e.to_string())?
}
