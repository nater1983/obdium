//! TPMS development frontend. No vehicle-specific diagnostic request or write
//! is dispatched. Preview data is decoded in Rust, not invented by the UI.

use super::ACTIVE_OBD;
use obdium::{
    diagnostics::transport::inspect_adapter,
    service::tpms::{
        availability, identify_target,
        manufacturers::{chrysler, toyota},
        protocol::normal_single_frame, TpmsOperation, TpmsTarget,
    },
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSlot {
    slot: u8,
    pressure_psi: Option<u8>,
    pressure_kpa: Option<f64>,
    sensor_id: Option<String>,
    candidate_temperature_c: Option<i16>,
    candidate_status: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    source: &'static str,
    module: &'static str,
    live_read: String,
    live_write: String,
    slots: Vec<PreviewSlot>,
    faults: Vec<String>,
    faults_available: bool,
}

fn error(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

#[tauri::command]
pub fn tpms_preview(profile: String) -> Result<Preview, String> {
    build_preview(&profile)
}

fn build_preview(profile: &str) -> Result<Preview, String> {
    let (make, model, year) = match profile {
        "compass" => ("Jeep", "Compass", 2014),
        "grand-cherokee" => ("Jeep", "Grand Cherokee", 2005),
        "toyota-chr" => ("Toyota", "C-HR", 2023),
        "toyota-corolla" => ("Toyota", "Corolla", 2022),
        _ => return Err("Unknown offline profile".into()),
    };
    let target = identify_target(make, model, year).ok_or("Profile not available")?;
    let mut preview = Preview {
        source: "",
        module: target.module_name(),
        live_read: error(availability(Some(target), TpmsOperation::ReadPressures)),
        live_write: error(availability(Some(target), TpmsOperation::RegisterSensorIds)),
        slots: Vec::new(),
        faults: Vec::new(),
        faults_available: false,
    };
    match target {
        TpmsTarget::JeepCompass2014Wcm | TpmsTarget::JeepGrandCherokee2005Wcm => {
            let mode = if target == TpmsTarget::JeepCompass2014Wcm {
                chrysler::ReadMode::ExperimentalCompass
            } else {
                chrysler::ReadMode::ReferenceOnly
            };
            preview.source = if target == TpmsTarget::JeepCompass2014Wcm {
                "OFFLINE — 2005 Grand Cherokee reference frames decoded in experimental Compass mode; NOT a Compass capture."
            } else {
                "OFFLINE — recorded 2005 Grand Cherokee WH reference responses; NOT live measurements."
            };
            let rx = chrysler::REFERENCE_RESPONSE_ID;
            let frame = [6, 0x61, 0x3b, 33, 32, 33, 30, 0xee];
            let pdu = normal_single_frame(rx, rx, &frame).map_err(error)?;
            let pressures = chrysler::decode_road_pressures(target, mode, rx, pdu).map_err(error)?;
            // Individual responses are separate reference fixtures; they do
            // not establish simultaneous observations or physical positions.
            let sensor_frames = [
                [0x61, 0x20, 0x21, 0x55, 1, 0xa3],
                [0x61, 0x21, 0x20, 0x59, 1, 0xa3],
                [0x61, 0x22, 0x21, 0x5b, 3, 0x83],
                [0x61, 0x23, 0x1e, 0x53, 1, 0xa3],
            ];
            for (pressure, sample) in pressures.into_iter().zip(sensor_frames) {
                let fields = chrysler::decode_sensor(target, mode, rx, pressure.slot, &sample)
                    .map_err(error)?.candidate_fields();
                preview.slots.push(PreviewSlot {
                    slot: pressure.slot,
                    pressure_psi: Some(pressure.raw_psi),
                    pressure_kpa: Some(pressure.kpa()),
                    sensor_id: None,
                    candidate_temperature_c: fields.temperature_c,
                    candidate_status: Some(format!("Raw battery bits: {}; trigger bits: {}; state bits: {}",
                        fields.battery_status_bits, fields.transmission_trigger_bits, fields.sensor_state_bits)),
                });
            }
            let faults = chrysler::decode_faults(target, mode, rx,
                &[0x58, 2, 0xa1, 0x02, 0x27, 0x40, 0x77, 0x27]).map_err(error)?;
            preview.faults = faults.iter().map(|f| format!("{} (raw status 0x{:02X})",
                f.code_string(), f.status)).collect();
            preview.faults_available = true;
        }
        TpmsTarget::ToyotaChr2023 | TpmsTarget::ToyotaCorolla2022 => {
            preview.source = "OFFLINE — synthetic Toyota legacy sensor-ID fixtures; NOT IDs registered to a vehicle.";
            let count = toyota::decode_count(toyota::RESPONSE_CAN_ID,
                &[0x2a, 4, 0x61, 6, 0x80, 0x80]).map_err(error)?;
            let mut ids = Vec::new();
            for slot in 1..=count {
                let bytes = (0x01a2_b3c0u32 + slot as u32).to_be_bytes();
                let frame = [0x2a, 6, 0x61, 0x0e + slot as u8, bytes[0], bytes[1], bytes[2], bytes[3]];
                ids.push(toyota::decode_sensor_id(slot, toyota::RESPONSE_CAN_ID, &frame).map_err(error)?);
            }
            let snapshot = toyota::Snapshot::new(count, ids).map_err(error)?;
            for (i, id) in snapshot.ids().iter().enumerate() {
                preview.slots.push(PreviewSlot {
                    slot: i as u8 + 1,
                    pressure_psi: None,
                    pressure_kpa: None,
                    sensor_id: Some(id.as_hex()),
                    candidate_temperature_c: None,
                    candidate_status: None,
                });
            }
        }
    }
    Ok(preview)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterReport {
    version: String,
    protocol: u8,
    automatic: bool,
}

/// The global registry is only held to clone/check the active connection.
/// Actual adapter I/O is performed on a blocking worker under the OBD mutex.
#[tauri::command]
pub async fn tpms_inspect_adapter() -> Result<AdapterReport, String> {
    tokio::task::spawn_blocking(|| {
        let obd = ACTIVE_OBD.lock().map_err(error)?.clone().ok_or("No active connection")?;
        let result = inspect_adapter(obd.as_ref());
        let still_active = ACTIVE_OBD.lock().map_err(error)?.as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &obd));
        if !still_active {
            return Err("Connection changed during inspection".into());
        }
        let report = result.map_err(error)?;
        Ok(AdapterReport { version: report.version, protocol: report.protocol, automatic: report.automatic })
    }).await.map_err(error)?
}

/// Explicit one-shot experimental read. No user-supplied command or CAN ID.
#[tauri::command]
pub async fn tpms_probe_compass(confirmed: bool, probe: String) -> Result<obdium::diagnostics::transport::probe::ProbeTrace, String> {
    use obdium::diagnostics::transport::probe::{compass_probe, ProbeKind};
    if !confirmed { return Err("Parked 2014 Compass confirmation required".into()); }
    let kind = match probe.as_str() {
        "identification" => ProbeKind::Identification,
        "pressure" => ProbeKind::Pressure,
        "faults" => ProbeKind::TroubleCodes,
        "sensor-1" => ProbeKind::Sensor(1),
        "sensor-2" => ProbeKind::Sensor(2),
        "sensor-3" => ProbeKind::Sensor(3),
        "sensor-4" => ProbeKind::Sensor(4),
        "sensor-5" => ProbeKind::Sensor(5),
        "status-1" => ProbeKind::SensorDiagnostic(1),
        "status-2" => ProbeKind::SensorDiagnostic(2),
        "status-3" => ProbeKind::SensorDiagnostic(3),
        "status-4" => ProbeKind::SensorDiagnostic(4),
        _ => return Err("Unknown experimental probe".into()),
    };
    tokio::task::spawn_blocking(move || {
        let obd = ACTIVE_OBD.lock().map_err(error)?.clone().ok_or("No active connection")?;
        compass_probe(obd.as_ref(), kind).map_err(error)
    }).await.map_err(error)?
}

/// User-initiated read using the active connection's decoded vehicle.
#[tauri::command]
pub async fn tpms_scan_live(confirmed: bool, research_identifiers: Option<bool>) -> Result<obdium::diagnostics::transport::probe::ProbeTrace, String> {
    if !confirmed { return Err("Park the vehicle with ignition on and engine off".into()); }
    tokio::task::spawn_blocking(move || {
        let obd = ACTIVE_OBD.lock().map_err(error)?.clone().ok_or("No active connection")?;
        let result = obdium::diagnostics::transport::probe::scan_live(obd.as_ref(), research_identifiers.unwrap_or(false));
        let active = ACTIVE_OBD.lock().map_err(error)?;
        if active.as_ref().is_some_and(|current| !Arc::ptr_eq(current, &obd)) {
            return Err("Connection changed during TPMS scan".into());
        }
        result
    }).await.map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_preview_is_not_live_and_decodes_reference() {
        let p = build_preview("compass").unwrap();
        assert!(p.source.contains("NOT a Compass capture"));
        assert_eq!(p.slots.len(), 4);
        assert_eq!(p.slots[0].pressure_psi, Some(33));
        assert!(p.slots.iter().all(|s| s.sensor_id.is_none()));
        assert_eq!(p.live_read, "UnverifiedTransport");
        assert_eq!(p.live_write, "WritesDisabled");
        assert_eq!(p.faults.len(), 2);
    }

    #[test]
    fn toyota_preview_is_synthetic_and_has_no_pressure() {
        for profile in ["toyota-chr", "toyota-corolla"] {
            let p = build_preview(profile).unwrap();
            assert!(p.source.contains("synthetic"));
            assert_eq!(p.slots.len(), 4);
            assert!(p.slots.iter().all(|s| s.sensor_id.is_some() && s.pressure_psi.is_none()));
            assert!(!p.faults_available);
            assert_eq!(p.live_write, "WritesDisabled");
        }
        assert!(build_preview("unknown").is_err());
    }
}
