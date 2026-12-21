//! Manufacturer-neutral TPMS domain model.
//!
//! Decoders should preserve unknown values as None and retain raw bytes. A
//! profile may supply candidate interpretations, but those must not be
//! presented as verified sensor health or physical wheel position.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WheelPosition {
    FrontLeft,
    FrontRight,
    RearLeft,
    RearRight,
    Spare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DataConfidence {
    /// Captured from the vehicle and validated against the selected module.
    VehicleValidated,
    /// Decoded using a documented reference from another vehicle/module.
    ReferenceOnly,
    /// A tentative field interpretation; raw data remains authoritative.
    Candidate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TpmsModuleIdentity {
    pub manufacturer: Option<String>,
    pub module_name: Option<String>,
    pub part_number: Option<String>,
    pub software_version: Option<String>,
    pub hardware_version: Option<String>,
    pub raw_identification: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TpmsSensor {
    /// Diagnostic storage slot. This is not necessarily a physical wheel.
    pub slot: u8,
    pub position: Option<WheelPosition>,
    pub sensor_id: Option<u32>,
    /// Canonical pressure unit throughout OBDium.
    pub pressure_kpa: Option<f64>,
    pub temperature_c: Option<f64>,
    pub battery_low: Option<bool>,
    pub pressure_loss: Option<bool>,
    pub signal_lost: Option<bool>,
    pub registered: Option<bool>,
    /// Original pressure byte/value as supplied by the module.
    pub raw_pressure: Option<u32>,
    pub raw_status: Option<Vec<u8>>,
    pub raw_fault_bits: Option<Vec<u8>>,
    pub raw_warning_bits: Option<Vec<u8>>,
    pub last_updated_unix_ms: Option<u64>,
    pub confidence: DataConfidence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TpmsFault {
    pub code: String,
    pub raw_status: Option<u8>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TpmsSnapshot {
    pub module: Option<TpmsModuleIdentity>,
    pub sensors: Vec<TpmsSensor>,
    pub faults: Vec<TpmsFault>,
    pub captured_at_unix_ms: Option<u64>,
}
