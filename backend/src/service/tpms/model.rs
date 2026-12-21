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
    /// Tentative temperature interpretation; not a validated measurement.
    pub candidate_temperature_c: Option<i16>,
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

/// Convert a validated transport-layer observation into the shared domain
/// model without filling in fields the module did not report.
impl TpmsSensor {
    pub fn from_observation(
        observation: &super::access::SensorObservation,
        confidence: DataConfidence,
    ) -> Self {
        Self {
            slot: observation.slot,
            position: None,
            sensor_id: observation.sensor_id,
            pressure_kpa: observation.pressure_kpa,
            temperature_c: None,
            candidate_temperature_c: observation.candidate_temperature_c,
            battery_low: None,
            pressure_loss: None,
            signal_lost: None,
            registered: None,
            raw_pressure: observation.raw_pressure.map(u32::from),
            raw_status: observation.raw_status.map(|value| vec![value]),
            raw_fault_bits: observation.raw_fault_bits.map(|value| vec![value]),
            raw_warning_bits: observation.raw_warning_bits.map(|value| vec![value]),
            last_updated_unix_ms: None,
            confidence,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::tpms::access::SensorObservation;

    #[test]
    fn conversion_preserves_unknowns_and_raw_fields() {
        let source = SensorObservation {
            slot: 2,
            sensor_id: None,
            pressure_kpa: Some(234.4),
            raw_pressure: Some(34),
            candidate_temperature_c: None,
            raw_status: Some(0xa3),
            raw_fault_bits: None,
            raw_warning_bits: None,
        };
        let sensor = TpmsSensor::from_observation(&source, DataConfidence::VehicleValidated);
        assert_eq!(sensor.slot, 2);
        assert_eq!(sensor.pressure_kpa, Some(234.4));
        assert_eq!(sensor.raw_pressure, Some(34));
        assert_eq!(sensor.raw_status, Some(vec![0xa3]));
        assert_eq!(sensor.sensor_id, None);
        assert_eq!(sensor.temperature_c, None);
        assert_eq!(sensor.candidate_temperature_c, None);
        assert_eq!(sensor.position, None);
        assert_eq!(sensor.battery_low, None);
    }

    #[test]
    fn candidate_temperature_is_not_promoted_to_validated_temperature() {
        let source = SensorObservation {
            slot: 1,
            candidate_temperature_c: Some(20),
            ..Default::default()
        };
        let sensor = TpmsSensor::from_observation(&source, DataConfidence::Candidate);
        assert_eq!(sensor.temperature_c, None);
        assert_eq!(sensor.candidate_temperature_c, Some(20));
    }
}
