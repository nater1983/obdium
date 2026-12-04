//! Shared read-only TPMS access catalog and response dispatcher.
//! A profile describes evidence, not authorization or live compatibility.
//! No arbitrary diagnostic commands, sessions or writes can be planned here.

use super::{manufacturers::{chrysler, toyota}, protocol::ProtocolError, TpmsTarget};
use crate::diagnostics::{isotp::reassembly::{reassemble, Addressing, ReassemblyError}, response::positive_response};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    Vehicle(TpmsTarget),
    HyundaiKiaReference,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Read {
    Identification,
    SensorCount,
    SensorId(u8),
    SensorIds,
    /// Research only: unclassified four-byte WCM record, not a sensor ID.
    CandidateIdentifier(u8),
    RoadPressures,
    Sensor(u8),
    SensorDiagnostic(u8),
    TroubleCodes,
    ActiveFaults,
    HistoricalFaults,
    SensorStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub tx: u32,
    pub rx: u32,
    pub addressing: Addressing,
    /// Reference network bitrate, not an instruction to change adapter settings.
    /// None means the network/routing is not established.
    pub bitrate: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPlan {
    profile: Profile,
    operation: Read,
    route: Route,
    request: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessError {
    UnsupportedOperation,
    InvalidSlot,
    Frame(ReassemblyError),
    Protocol(ProtocolError),
    Incomplete { received: usize, declared: usize },
}

impl From<ProtocolError> for AccessError {
    fn from(e: ProtocolError) -> Self { Self::Protocol(e) }
}
impl From<crate::diagnostics::ProtocolError> for AccessError {
    fn from(e: crate::diagnostics::ProtocolError) -> Self { Self::Protocol(e.into()) }
}
impl From<ReassemblyError> for AccessError {
    fn from(e: ReassemblyError) -> Self { Self::Frame(e) }
}

/// Every field is optional unless the reference provides it. Slot is not
/// wheel position. Raw values are retained; none of these are verified live.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorObservation {
    pub slot: u8,
    pub sensor_id: Option<u32>,
    pub pressure_kpa: Option<f64>,
    pub raw_pressure: Option<u8>,
    pub candidate_temperature_c: Option<i16>,
    pub raw_status: Option<u8>,
    pub raw_fault_bits: Option<u8>,
    pub raw_warning_bits: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaultObservation {
    pub code: String,
    pub raw_status: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum ReadResult {
    Identification(Vec<u8>),
    SensorCount(usize),
    Sensors(Vec<SensorObservation>),
    Faults(Vec<FaultObservation>),
    /// Matched service response; the data layout is not established.
    Raw(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub raw_pdu: Vec<u8>,
    pub result: ReadResult,
    pub verified: bool,
}

impl ReadPlan {
    pub fn new(profile: Profile, operation: Read) -> Result<Self, AccessError> {
        let (route, request) = match profile {
            Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm | TpmsTarget::JeepGrandCherokee2005Wcm) => {
                let bitrate = match profile {
                    Profile::Vehicle(TpmsTarget::JeepGrandCherokee2005Wcm) => Some(83_333),
                    _ => None, // Compass internal route remains unverified.
                };
                let route = Route { tx: chrysler::REFERENCE_REQUEST_ID, rx: chrysler::REFERENCE_RESPONSE_ID,
                    addressing: Addressing::Normal, bitrate };
                let request = match operation {
                    Read::Identification => vec![0x1a, 0x87],
                    Read::RoadPressures => vec![0x21, 0x3b],
                    Read::Sensor(slot) if (1..=5).contains(&slot) => vec![0x21, 0x1f + slot],
                    Read::SensorDiagnostic(slot) if (1..=4).contains(&slot) => vec![0x21, 0x24 + slot],
                    Read::Sensor(_) | Read::SensorDiagnostic(_) => return Err(AccessError::InvalidSlot),
                    Read::TroubleCodes => vec![0x18, 0x00, 0xff, 0x00],
                    Read::CandidateIdentifier(slot) if profile == Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm) => {
                        if !(1..=4).contains(&slot) { return Err(AccessError::InvalidSlot); }
                        vec![0x21, 0x2f + slot]
                    }
                    _ => return Err(AccessError::UnsupportedOperation),
                };
                (route, request)
            }
            Profile::Vehicle(TpmsTarget::ToyotaChr2023 | TpmsTarget::ToyotaCorolla2022) => {
                let route = Route { tx: toyota::REQUEST_CAN_ID, rx: toyota::RESPONSE_CAN_ID,
                    addressing: Addressing::Extended(toyota::EXTENDED_ADDRESS), bitrate: Some(500_000) };
                let request = match operation {
                    Read::SensorCount => vec![0x21, 0x06],
                    Read::SensorId(slot) if (1..=5).contains(&slot) => vec![0x21, 0x0e + slot],
                    Read::SensorId(_) => return Err(AccessError::InvalidSlot),
                    _ => return Err(AccessError::UnsupportedOperation),
                };
                (route, request)
            }
            Profile::HyundaiKiaReference => {
                // Research-only: DohyunKang/TPMS_DTC, no verified vehicle fitment.
                let route = Route { tx: 0x7d6, rx: 0x7de, addressing: Addressing::Normal, bitrate: Some(500_000) };
                let request = match operation {
                    Read::Identification => vec![0x1a, 0x87],
                    Read::SensorIds => vec![0x1a, 0x8b],
                    Read::SensorStatus => vec![0x21, 0x06],
                    Read::ActiveFaults => vec![0x18, 0x00, 0x40, 0x00],
                    Read::HistoricalFaults => vec![0x18, 0x01, 0x40, 0x00],
                    _ => return Err(AccessError::UnsupportedOperation),
                };
                (route, request)
            }
        };
        Ok(Self { profile, operation, route, request })
    }

    pub fn route(&self) -> Route { self.route }
    pub fn request(&self) -> &[u8] { &self.request }

    /// Only catalogued read requests can produce a frame.
    pub fn request_frame(&self) -> [u8; 8] {
        let mut frame = [0; 8];
        let offset = match self.route.addressing {
            Addressing::Normal => 0,
            Addressing::Extended(address) => { frame[0] = address; 1 }
        };
        frame[offset] = self.request.len() as u8;
        frame[offset + 1..offset + 1 + self.request.len()].copy_from_slice(&self.request);
        frame
    }

    /// Validate source, addressing, completeness and service before decoding.
    /// No partial or padded-out sensor data becomes an observation.
    pub fn decode(&self, frames: &[(u32, &[u8])]) -> Result<Observation, AccessError> {
        let assembly = reassemble(frames, self.route.rx, self.route.addressing, 512)?;
        if !assembly.is_complete() {
            return Err(AccessError::Incomplete { received: assembly.payload.len(), declared: assembly.declared_length });
        }
        let pdu = &assembly.payload;
        let service = self.request[0];
        let identifier = if service == 0x18 { &[][..] } else { &self.request[1..] };
        let data = positive_response(pdu, service, identifier)?;
        let result = match self.profile {
            Profile::Vehicle(target @ (TpmsTarget::JeepCompass2014Wcm | TpmsTarget::JeepGrandCherokee2005Wcm)) => {
                let mode = if target == TpmsTarget::JeepCompass2014Wcm { chrysler::ReadMode::ExperimentalCompass } else { chrysler::ReadMode::ReferenceOnly };
                let rx = self.route.rx;
                match self.operation {
                    Read::Identification if !data.is_empty() => ReadResult::Identification(data.to_vec()),
                    Read::CandidateIdentifier(_) if data.len() == 4 => ReadResult::Raw(data.to_vec()),
                    Read::RoadPressures => ReadResult::Sensors(chrysler::decode_road_pressures(target, mode, rx, pdu)?.into_iter().map(|p| SensorObservation {
                        slot: p.slot, pressure_kpa: Some(p.kpa()), raw_pressure: Some(p.raw_psi), ..Default::default()
                    }).collect()),
                    Read::Sensor(slot) => {
                        let s = chrysler::decode_sensor(target, mode, rx, slot, pdu)?;
                        ReadResult::Sensors(vec![SensorObservation { slot, raw_pressure: Some(s.pressure.raw_psi),
                            candidate_temperature_c: s.candidate_fields().temperature_c, raw_status: Some(s.unclassified[2]),
                            ..Default::default() }])
                    }
                    Read::SensorDiagnostic(slot) => {
                        let s = chrysler::decode_sensor_diagnostic(target, mode, rx, slot, pdu)?;
                        ReadResult::Sensors(vec![SensorObservation { slot, raw_fault_bits: Some(s.raw_fault_bits),
                            raw_warning_bits: Some(s.raw_warning_bits), ..Default::default() }])
                    }
                    Read::TroubleCodes => ReadResult::Faults(chrysler::decode_faults(target, mode, rx, pdu)?.into_iter().map(|f| FaultObservation {
                        code: f.code_string(), raw_status: f.status,
                    }).collect()),
                    _ => return Err(ProtocolError::InvalidLength.into()),
                }
            }
            Profile::Vehicle(TpmsTarget::ToyotaChr2023 | TpmsTarget::ToyotaCorolla2022) => match self.operation {
                Read::SensorCount => ReadResult::SensorCount(toyota::decode_count_data(data)?),
                Read::SensorId(slot) => ReadResult::Sensors(vec![SensorObservation { slot,
                    sensor_id: Some(toyota::SensorId::from_data(data)?.value()), ..Default::default() }]),
                _ => return Err(AccessError::UnsupportedOperation),
            },
            Profile::HyundaiKiaReference => match self.operation {
                Read::Identification if !data.is_empty() => ReadResult::Identification(data.to_vec()),
                Read::SensorIds if data.len() == 16 => ReadResult::Sensors(data.chunks_exact(4).enumerate().map(|(i,b)| SensorObservation {
                    slot: i as u8 + 1, sensor_id: Some(u32::from_be_bytes([b[0],b[1],b[2],b[3]])), ..Default::default()
                }).collect()),
                Read::SensorStatus | Read::ActiveFaults | Read::HistoricalFaults => ReadResult::Raw(data.to_vec()),
                _ => return Err(ProtocolError::InvalidLength.into()),
            },
        };
        Ok(Observation { raw_pdu: assembly.payload, result, verified: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const COMPASS: Profile = Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm);
    const TOYOTA: Profile = Profile::Vehicle(TpmsTarget::ToyotaCorolla2022);

    #[test]
    fn plans_are_profile_specific_and_read_only() {
        let p = ReadPlan::new(COMPASS, Read::RoadPressures).unwrap();
        assert_eq!(p.request_frame(), [2,0x21,0x3b,0,0,0,0,0]);
        assert_eq!(p.route().bitrate, None);
        let p = ReadPlan::new(TOYOTA, Read::SensorId(5)).unwrap();
        assert_eq!(p.request_frame(), [0x2a,2,0x21,0x13,0,0,0,0]);
        assert_eq!(ReadPlan::new(COMPASS, Read::SensorIds), Err(AccessError::UnsupportedOperation));
        assert_eq!(ReadPlan::new(COMPASS, Read::Sensor(0)), Err(AccessError::InvalidSlot));
        assert_eq!(ReadPlan::new(TOYOTA, Read::SensorId(6)), Err(AccessError::InvalidSlot));
    }
    #[test]
    fn compass_candidate_identifier_is_raw_and_strict() {
        for slot in 1..=5 {
            assert_eq!(ReadPlan::new(COMPASS, Read::SensorId(slot)), Err(AccessError::UnsupportedOperation));
        }
        for slot in 1..=4 {
            let p = ReadPlan::new(COMPASS, Read::CandidateIdentifier(slot)).unwrap();
            let id = 0x2f + slot;
            assert_eq!(p.request_frame(), [2, 0x21, id, 0, 0, 0, 0, 0]);
            let frame = [6, 0x61, id, 0xe0, 0x01, 0x49, 0x35, 0xc0];
            let o = p.decode(&[(0x500, &frame)]).unwrap();
            assert!(!o.verified);
            assert_eq!(o.result, ReadResult::Raw(vec![0xe0, 1, 0x49, 0x35]));
            assert!(p.decode(&[(0x501, &frame)]).is_err());
            assert!(p.decode(&[(0x500, &[5, 0x61, id, 1, 2, 3, 0, 0])]).is_err());
            assert!(p.decode(&[(0x500, &[6, 0x61, id + 1, 1, 2, 3, 4, 0])]).is_err());
        }
        assert_eq!(ReadPlan::new(COMPASS, Read::CandidateIdentifier(0)), Err(AccessError::InvalidSlot));
        assert_eq!(ReadPlan::new(COMPASS, Read::CandidateIdentifier(5)), Err(AccessError::InvalidSlot));
        assert_eq!(ReadPlan::new(TOYOTA, Read::CandidateIdentifier(1)), Err(AccessError::UnsupportedOperation));
        assert_eq!(ReadPlan::new(Profile::Vehicle(TpmsTarget::JeepGrandCherokee2005Wcm), Read::CandidateIdentifier(1)), Err(AccessError::UnsupportedOperation));
    }
    #[test]
    fn pressure_decode_keeps_unknowns_unknown() {
        let p = ReadPlan::new(COMPASS, Read::RoadPressures).unwrap();
        let o = p.decode(&[(0x500, &[6,0x61,0x3b,33,32,33,30,0xee])]).unwrap();
        assert!(!o.verified);
        let ReadResult::Sensors(s) = o.result else { panic!("wrong result") };
        assert_eq!(s.len(),4);
        assert_eq!(s[0].raw_pressure,Some(33));
        assert_eq!(s[0].sensor_id,None);
        assert_eq!(s[0].raw_status,None);
    }
    #[test]
    fn toyota_extended_address_and_id_mask() {
        let p = ReadPlan::new(TOYOTA, Read::SensorId(1)).unwrap();
        let o = p.decode(&[(0x758,&[0x2a,6,0x61,0x0f,0xa1,0x23,0x45,0x67])]).unwrap();
        let ReadResult::Sensors(s) = o.result else { panic!("wrong result") };
        assert_eq!(s[0].sensor_id,Some(0x01234567));
        assert!(p.decode(&[(0x758,&[0x2b,6,0x61,0x0f,0xa1,0x23,0x45,0x67])]).is_err());
    }
    #[test]
    fn hyundai_reference_preserves_full_width_and_rejects_partial() {
        let p = ReadPlan::new(Profile::HyundaiKiaReference, Read::SensorIds).unwrap();
        let first = [0x10,18,0x5a,0x8b,0x81,2,3,4];
        let second = [0x21,0,0,0,2,0,0,0];
        let last = [0x22,3,0,0,0,4,0xee,0xee];
        assert!(matches!(p.decode(&[(0x7de,&first)]),Err(AccessError::Incomplete{..})));
        let o=p.decode(&[(0x7de,&first),(0x7de,&second),(0x7de,&last)]).unwrap();
        let ReadResult::Sensors(s) = o.result else { panic!("wrong result") };
        assert_eq!(s[0].sensor_id,Some(0x81020304));
        assert_eq!(s[3].sensor_id,Some(4));
    }
    #[test]
    fn wrong_sender_service_and_negative_are_not_observations() {
        let p = ReadPlan::new(COMPASS, Read::RoadPressures).unwrap();
        assert!(p.decode(&[(0x501,&[6,0x61,0x3b,33,32,33,30])]).is_err());
        assert!(p.decode(&[(0x500,&[6,0x61,0x3c,33,32,33,30])]).is_err());
        assert_eq!(p.decode(&[(0x500,&[3,0x7f,0x21,0x31])]),Err(AccessError::Protocol(ProtocolError::NegativeResponse{service:0x21,code:0x31})));
    }
}
