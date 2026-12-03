//! Offline decoder for the recorded 2005 Jeep Grand Cherokee WH 3.0 CRD WCM.
//! Reference: latonita/jeep-canbus, see docs/tpms-development.md.
//! The Compass is an explicit experimental read-only candidate, not verified.
//! Consumes reassembled PDUs and never sends traffic. Candidate field
//! interpretations remain separate from raw observations.

use super::super::{protocol::{read_response, ProtocolError}, TpmsTarget};

pub const REFERENCE_REQUEST_ID: u32 = 0x600;
pub const REFERENCE_RESPONSE_ID: u32 = 0x500;

/// Observed raw pressure byte, interpreted as psi by the reference.
/// Zero, 255 and other unusual values are retained as raw observations:
/// sensor presence/validity cannot yet be established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PressureSample {
    pub slot: u8,
    pub raw_psi: u8,
}

impl PressureSample {
    pub fn kpa(self) -> f64 {
        f64::from(self.raw_psi) * 6.894757293168
    }
}

/// An explicit opt-in for testing the reference response layout on Compass.
/// This is an offline decoding choice, never authorization to send commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadMode {
    #[default]
    ReferenceOnly,
    ExperimentalCompass,
}

/// Separate vehicle identity from confidence in the reference layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadCompatibility {
    ReferenceCandidate,
    ExperimentalReadOnly,
}

pub fn read_compatibility(target: TpmsTarget, mode: ReadMode)
    -> Result<ReadCompatibility, ProtocolError>
{
    match (target, mode) {
        (TpmsTarget::JeepGrandCherokee2005Wcm, ReadMode::ReferenceOnly) =>
            Ok(ReadCompatibility::ReferenceCandidate),
        (TpmsTarget::JeepCompass2014Wcm, ReadMode::ExperimentalCompass) =>
            Ok(ReadCompatibility::ExperimentalReadOnly),
        _ => Err(ProtocolError::UnsupportedProfile),
    }
}

fn check_reference(target: TpmsTarget, mode: ReadMode, sender: u32)
    -> Result<(), ProtocolError>
{
    read_compatibility(target, mode)?;
    if sender != REFERENCE_RESPONSE_ID {
        return Err(ProtocolError::UnexpectedSender);
    }
    Ok(())
}

pub fn decode_road_pressures(
    target: TpmsTarget,
    mode: ReadMode,
    sender: u32,
    pdu: &[u8],
) -> Result<[PressureSample; 4], ProtocolError> {
    check_reference(target, mode, sender)?;
    let bytes: [u8; 4] = read_response(pdu, 0x21, 0x3b)?
        .try_into().map_err(|_| ProtocolError::InvalidLength)?;
    Ok(std::array::from_fn(|i| PressureSample {
        slot: i as u8 + 1,
        raw_psi: bytes[i],
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorSample {
    pub pressure: PressureSample,
    /// Not a validated temperature, sensor ID, or status interpretation.
    pub unclassified: [u8; 3],
    /// Optional seventh PDU byte, retained without interpretation.
    pub extra_byte: Option<u8>,
}

pub fn decode_sensor(
    target: TpmsTarget,
    mode: ReadMode,
    sender: u32,
    slot: u8,
    pdu: &[u8],
) -> Result<SensorSample, ProtocolError> {
    check_reference(target, mode, sender)?;
    if !(1..=5).contains(&slot) {
        return Err(ProtocolError::InvalidSlot);
    }
    let data = read_response(pdu, 0x21, 0x1f + slot)?;
    if !matches!(data.len(), 4 | 5) {
        return Err(ProtocolError::InvalidLength);
    }
    Ok(SensorSample {
        pressure: PressureSample { slot, raw_psi: data[0] },
        unclassified: [data[1], data[2], data[3]],
        extra_byte: data.get(4).copied(),
    })
}

/// Unverified interpretations from the Hiworld reference. These values
/// do not establish sensor health or presence, especially on Compass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CandidateSensorFields {
    pub temperature_raw: u8,
    pub temperature_c: Option<i16>,
    pub battery_status_bits: u8,
    pub transmission_trigger_bits: u8,
    pub sensor_state_bits: u8,
}

impl SensorSample {
    /// Preserve raw bytes. The reference is inconsistent about temperature
    /// validation and individual pressure offset; prefer 21 3B for pressure.
    pub fn candidate_fields(self) -> CandidateSensorFields {
        let temperature_raw = self.unclassified[0];
        let status = self.unclassified[2];
        CandidateSensorFields {
            temperature_raw,
            temperature_c: if temperature_raw == 0xff {
                None
            } else {
                Some(i16::from(temperature_raw) - 50)
            },
            battery_status_bits: (status >> 2) & 3,
            transmission_trigger_bits: (status >> 4) & 3,
            sensor_state_bits: (status >> 6) & 3,
        }
    }
}

impl CandidateSensorFields {
    pub fn battery_low_candidate(self) -> bool {
        self.battery_status_bits == 1
    }

    /// A transmission trigger, not proof of a current leak.
    pub fn pressure_loss_trigger_candidate(self) -> bool {
        self.transmission_trigger_bits == 2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorDiagnostic {
    pub slot: u8,
    pub raw_fault_bits: u8,
    pub raw_warning_bits: u8,
}

impl SensorDiagnostic {
    /// Vendor database interpretation, not confirmed by a warning-state capture.
    pub fn low_pressure_warning_candidate(self) -> bool {
        self.raw_warning_bits & 1 != 0
    }
}

pub fn decode_sensor_diagnostic(
    target: TpmsTarget,
    mode: ReadMode,
    sender: u32,
    slot: u8,
    pdu: &[u8],
) -> Result<SensorDiagnostic, ProtocolError> {
    check_reference(target, mode, sender)?;
    if !(1..=4).contains(&slot) {
        return Err(ProtocolError::InvalidSlot);
    }
    let bytes: [u8; 2] = read_response(pdu, 0x21, 0x24 + slot)?
        .try_into().map_err(|_| ProtocolError::InvalidLength)?;
    Ok(SensorDiagnostic {
        slot,
        raw_fault_bits: bytes[0],
        raw_warning_bits: bytes[1],
    })
}

/// Preserve raw status instead of inventing a live/cleared state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WcmFault {
    pub code: u16,
    pub status: u8,
}

impl WcmFault {
    pub fn code_string(self) -> String {
        let prefix = ['P', 'C', 'B', 'U'][usize::from(self.code >> 14)];
        format!("{prefix}{:04X}", self.code & 0x3fff)
    }
}

/// Reference response to service 0x18: 0x58, record count, then
/// three bytes per record. Input must exclude ISO-TP padding. No clear
/// operation is provided.
pub fn decode_faults(
    target: TpmsTarget,
    mode: ReadMode,
    sender: u32,
    pdu: &[u8],
) -> Result<Vec<WcmFault>, ProtocolError> {
    check_reference(target, mode, sender)?;
    if let [0x7f, 0x18, code] = pdu {
        return Err(ProtocolError::NegativeResponse { service: 0x18, code: *code });
    }
    if pdu.first() != Some(&0x58) {
        return Err(ProtocolError::UnexpectedResponse);
    }
    let count = usize::from(*pdu.get(1).ok_or(ProtocolError::InvalidLength)?);
    if pdu.len() != 2 + count * 3 {
        return Err(ProtocolError::InvalidLength);
    }
    Ok(pdu[2..].chunks_exact(3).map(|record| WcmFault {
        code: u16::from_be_bytes([record[0], record[1]]),
        status: record[2],
    }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: TpmsTarget = TpmsTarget::JeepGrandCherokee2005Wcm;
    const RX: u32 = REFERENCE_RESPONSE_ID;
    const ROAD: [u8; 6] = [0x61, 0x3b, 0x21, 0x20, 0x21, 0x1e];
    const FAULTS: [u8; 8] = [0x58, 2, 0xa1, 0x02, 0x27, 0x40, 0x77, 0x27];

    #[test]
    fn recorded_four_road_pressures() {
        let samples = decode_road_pressures(TARGET, ReadMode::ReferenceOnly, RX, &ROAD).unwrap();
        assert_eq!(samples.map(|s| s.slot), [1, 2, 3, 4]);
        assert_eq!(samples.map(|s| s.raw_psi), [33, 32, 33, 30]);
        assert!((samples[0].kpa() - 227.527).abs() < 0.001);
    }

    #[test]
    fn recorded_sensor_and_spare_samples() {
        let sample = decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1, &[0x61, 0x20, 0x21, 0x55, 1, 0xa3]).unwrap();
        assert_eq!(sample.pressure, PressureSample { slot: 1, raw_psi: 33 });
        assert_eq!(sample.unclassified, [0x55, 1, 0xa3]);
        let spare = decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 5, &[0x61, 0x24, 7, 0x4c, 1, 0x83]).unwrap();
        assert_eq!(spare.pressure.raw_psi, 7);
        assert_eq!(spare.pressure.slot, 5);
    }

    #[test]
    fn both_sensor_lengths_preserve_raw_data() {
        use super::super::super::protocol::normal_single_frame;
        let frame = [7, 0x61, 0x20, 0x20, 0x5a, 0, 0x14, 0x91];
        let pdu = normal_single_frame(RX, RX, &frame).unwrap();
        let full = decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1, pdu).unwrap();
        assert_eq!(full.extra_byte, Some(0x91));
        let short = decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1, &pdu[..6]).unwrap();
        assert_eq!(short.extra_byte, None);
        assert_eq!(short.unclassified, full.unclassified);
        assert_eq!(decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1, &pdu[..5]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1,
            &[0x61, 0x20, 1, 2, 3, 4, 5, 6]), Err(ProtocolError::InvalidLength));
    }

    #[test]
    fn candidate_fields_preserve_low_pressure_and_unknown_temperature() {
        let sample = decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1,
            &[0x61, 0x20, 0x20, 0x5a, 0, 0xa4, 0]).unwrap();
        let fields = sample.candidate_fields();
        assert_eq!(fields.temperature_c, Some(40));
        assert!(fields.battery_low_candidate());
        assert!(fields.pressure_loss_trigger_candidate());
        assert_eq!(fields.sensor_state_bits, 2);
        let low = decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 1,
            &[0x61, 0x20, 5, 0xff, 0, 0]).unwrap();
        assert_eq!(low.candidate_fields().temperature_c, None);
        assert_eq!(low.pressure.raw_psi, 5);
    }

    #[test]
    fn diagnostic_warning_preserves_raw_bits() {
        let sample = decode_sensor_diagnostic(TARGET, ReadMode::ReferenceOnly, RX, 1,
            &[0x61, 0x25, 0x80, 0x81]).unwrap();
        assert_eq!(sample.raw_fault_bits, 0x80);
        assert_eq!(sample.raw_warning_bits, 0x81);
        assert!(sample.low_pressure_warning_candidate());
        assert_eq!(decode_sensor_diagnostic(TARGET, ReadMode::ReferenceOnly, RX, 2,
            &[0x61, 0x25, 0, 1]), Err(ProtocolError::UnexpectedResponse));
        assert_eq!(decode_sensor_diagnostic(TARGET, ReadMode::ReferenceOnly, RX, 5,
            &[0x61, 0x29, 0, 1]), Err(ProtocolError::InvalidSlot));
        assert_eq!(decode_sensor_diagnostic(TARGET, ReadMode::ReferenceOnly, RX, 1,
            &[0x61, 0x25, 0]), Err(ProtocolError::InvalidLength));
    }

    #[test]
    fn rejects_other_profiles_and_sender() {
        for target in [TpmsTarget::JeepCompass2014Wcm, TpmsTarget::ToyotaChr2023,
            TpmsTarget::ToyotaCorolla2022] {
            assert_eq!(decode_road_pressures(target, ReadMode::ReferenceOnly, RX, &ROAD),
                Err(ProtocolError::UnsupportedProfile));
        }
        assert_eq!(decode_road_pressures(TARGET, ReadMode::ReferenceOnly, 0x501, &ROAD),
            Err(ProtocolError::UnexpectedSender));
    }

    #[test]
    fn compass_can_experiment_with_reference_layout() {
        let target = TpmsTarget::JeepCompass2014Wcm;
        let mode = ReadMode::ExperimentalCompass;
        assert_eq!(read_compatibility(target, mode), Ok(ReadCompatibility::ExperimentalReadOnly));
        assert_eq!(decode_road_pressures(target, mode, RX, &ROAD).unwrap()
            .map(|sample| sample.raw_psi), [33, 32, 33, 30]);
        assert_eq!(decode_sensor(target, mode, RX, 1, &[0x61, 0x20, 33, 0x55, 1, 0xa3])
            .unwrap().pressure.raw_psi, 33);
        assert_eq!(decode_faults(target, mode, RX, &FAULTS).unwrap()[1].code_string(), "C0077");
        // These are Grand Cherokee fixtures, NOT a Compass capture.
        use super::super::super::{availability, TpmsAvailability, TpmsOperation};
        assert_eq!(availability(Some(target), TpmsOperation::ReadPressures),
            TpmsAvailability::UnverifiedTransport);
        assert_eq!(availability(Some(target), TpmsOperation::RegisterSensorIds),
            TpmsAvailability::WritesDisabled);
    }

    #[test]
    fn experimental_mode_retains_strict_response_checks() {
        let target = TpmsTarget::JeepCompass2014Wcm;
        let mode = ReadMode::ExperimentalCompass;
        assert_eq!(decode_road_pressures(target, mode, 0x501, &ROAD),
            Err(ProtocolError::UnexpectedSender));
        assert_eq!(decode_road_pressures(target, mode, RX, &ROAD[..5]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(decode_sensor(target, mode, RX, 2, &[0x61, 0x20, 1, 2, 3, 4]),
            Err(ProtocolError::UnexpectedResponse));
        assert_eq!(decode_faults(target, mode, RX, &[0x7f, 0x18, 0x78]),
            Err(ProtocolError::NegativeResponse { service: 0x18, code: 0x78 }));
        for other in [TpmsTarget::ToyotaChr2023, TpmsTarget::ToyotaCorolla2022, TARGET] {
            assert_eq!(read_compatibility(other, mode), Err(ProtocolError::UnsupportedProfile));
        }
        assert_eq!(read_compatibility(target, ReadMode::ReferenceOnly),
            Err(ProtocolError::UnsupportedProfile));
    }

    #[test]
    fn rejects_malformed_or_unrelated_pressure_reply() {
        assert_eq!(decode_road_pressures(TARGET, ReadMode::ReferenceOnly, RX, &ROAD[..5]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(decode_road_pressures(TARGET, ReadMode::ReferenceOnly, RX, &[0x61, 0x3b, 1, 2, 3, 4, 5]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 2, &[0x61, 0x20, 1, 2, 3, 4]),
            Err(ProtocolError::UnexpectedResponse));
        assert_eq!(decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 0, &[]), Err(ProtocolError::InvalidSlot));
        assert_eq!(decode_sensor(TARGET, ReadMode::ReferenceOnly, RX, 6, &[]), Err(ProtocolError::InvalidSlot));
    }

    #[test]
    fn preserves_negative_and_pending_responses() {
        assert_eq!(decode_road_pressures(TARGET, ReadMode::ReferenceOnly, RX, &[0x7f, 0x21, 0x33]),
            Err(ProtocolError::NegativeResponse { service: 0x21, code: 0x33 }));
        assert_eq!(decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &[0x7f, 0x18, 0x78]),
            Err(ProtocolError::NegativeResponse { service: 0x18, code: 0x78 }));
        assert_eq!(decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &[0x7f, 0x21, 0x78]),
            Err(ProtocolError::UnexpectedResponse));
    }

    #[test]
    fn recorded_faults_preserve_status() {
        let faults = decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &FAULTS).unwrap();
        assert_eq!(faults.len(), 2);
        assert_eq!(faults[0].code_string(), "B2102");
        assert_eq!(faults[1].code_string(), "C0077");
        assert_eq!(faults[1].status, 0x27);
    }

    #[test]
    fn fault_count_must_match_and_padding_is_not_a_record() {
        assert_eq!(decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &FAULTS[..7]), Err(ProtocolError::InvalidLength));
        let mut extra = FAULTS.to_vec();
        extra.extend_from_slice(&[0x50, 0x20, 0x00]);
        assert_eq!(decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &extra), Err(ProtocolError::InvalidLength));
        assert_eq!(decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &[0x58, 0]).unwrap().len(), 0);
        assert_eq!(decode_faults(TARGET, ReadMode::ReferenceOnly, RX, &[0x58]), Err(ProtocolError::InvalidLength));
    }
}
