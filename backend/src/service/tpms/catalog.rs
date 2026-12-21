//! Data-driven TPMS profile metadata.
//!
//! This catalog describes known routes and evidence. It does not itself send
//! diagnostic traffic or authorize writes. Individual decoders remain
//! manufacturer/module-specific.

use super::{access::{Profile, Read, Route}, TpmsTarget};
use crate::diagnostics::isotp::reassembly::Addressing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Evidence {
    VehicleCapture,
    CrossVehicleReference,
    ResearchCandidate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    Identification,
    AggregatePressure,
    IndividualSensor,
    SensorDiagnostics,
    SensorIds,
    SensorCount,
    TroubleCodes,
    SensorStatus,
    CandidateIdentifier,
}

#[derive(Debug, Clone, Copy)]
pub struct ProfileDescriptor {
    pub key: &'static str,
    pub make: Option<&'static str>,
    pub model: Option<&'static str>,
    pub year: Option<u16>,
    pub module_name: &'static str,
    pub route: Route,
    pub evidence: Evidence,
    pub operations: &'static [OperationKind],
    pub captured_part_numbers: &'static [&'static str],
}

impl ProfileDescriptor {
    pub fn supports(&self, read: Read) -> bool {
        let kind = match read {
            Read::Identification => OperationKind::Identification,
            Read::RoadPressures => OperationKind::AggregatePressure,
            Read::Sensor(_) => OperationKind::IndividualSensor,
            Read::SensorDiagnostic(_) => OperationKind::SensorDiagnostics,
            Read::SensorId(_) | Read::SensorIds => OperationKind::SensorIds,
            Read::SensorCount => OperationKind::SensorCount,
            Read::TroubleCodes | Read::ActiveFaults | Read::HistoricalFaults => OperationKind::TroubleCodes,
            Read::CandidateIdentifier(_) => OperationKind::CandidateIdentifier,
            Read::SensorStatus => OperationKind::SensorStatus,
        };
        self.operations.contains(&kind)
    }

    pub fn identifies_part_number(&self, value: &str) -> bool {
        self.captured_part_numbers.iter().any(|known| value == *known)
    }
}

const CHRYSLER_COMPASS_OPS: &[OperationKind] = &[
    OperationKind::Identification,
    OperationKind::AggregatePressure,
    OperationKind::IndividualSensor,
    OperationKind::SensorDiagnostics,
    OperationKind::TroubleCodes,
    OperationKind::CandidateIdentifier,
];
const CHRYSLER_REFERENCE_OPS: &[OperationKind] = &[
    OperationKind::Identification,
    OperationKind::AggregatePressure,
    OperationKind::IndividualSensor,
    OperationKind::SensorDiagnostics,
    OperationKind::TroubleCodes,
];
const TOYOTA_OPS: &[OperationKind] = &[
    OperationKind::SensorCount,
    OperationKind::SensorIds,
];
const HYUNDAI_REFERENCE_OPS: &[OperationKind] = &[
    OperationKind::Identification,
    OperationKind::SensorIds,
    OperationKind::SensorStatus,
    OperationKind::TroubleCodes,
];

/// Resolve a profile from an exact captured module part number.
/// Unknown or ambiguous part numbers intentionally produce no match.
pub fn identify_by_part_number(value: &str) -> Option<Profile> {
    [
        Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm),
        Profile::Vehicle(TpmsTarget::JeepGrandCherokee2005Wcm),
        Profile::Vehicle(TpmsTarget::ToyotaChr2023),
        Profile::Vehicle(TpmsTarget::ToyotaCorolla2022),
        Profile::HyundaiKiaReference,
    ]
    .into_iter()
    .find(|profile| descriptor(*profile).identifies_part_number(value))
}

pub fn descriptor(profile: Profile) -> ProfileDescriptor {
    match profile {
        Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm) => ProfileDescriptor {
            key: "jeep-compass-2014-wcm",
            make: Some("Jeep"),
            model: Some("Compass"),
            year: Some(2014),
            module_name: "Wireless Control Module (WCM)",
            route: Route { tx: 0x600, rx: 0x500, addressing: Addressing::Normal, bitrate: Some(500_000) },
            evidence: Evidence::VehicleCapture,
            operations: CHRYSLER_COMPASS_OPS,
            captured_part_numbers: &["05026218AQ"],
        },
        Profile::Vehicle(TpmsTarget::JeepGrandCherokee2005Wcm) => ProfileDescriptor {
            key: "jeep-grand-cherokee-2005-wcm",
            make: Some("Jeep"),
            model: Some("Grand Cherokee"),
            year: Some(2005),
            module_name: "Wireless Control Module (WCM)",
            route: Route { tx: 0x600, rx: 0x500, addressing: Addressing::Normal, bitrate: Some(83_333) },
            evidence: Evidence::CrossVehicleReference,
            operations: CHRYSLER_REFERENCE_OPS,
            captured_part_numbers: &[],
        },
        Profile::Vehicle(TpmsTarget::ToyotaChr2023) => ProfileDescriptor {
            key: "toyota-c-hr-2023-tpms",
            make: Some("Toyota"),
            model: Some("C-HR"),
            year: Some(2023),
            module_name: "TPMS control module",
            route: Route { tx: 0x750, rx: 0x758, addressing: Addressing::Extended(0x2a), bitrate: Some(500_000) },
            evidence: Evidence::CrossVehicleReference,
            operations: TOYOTA_OPS,
            captured_part_numbers: &[],
        },
        Profile::Vehicle(TpmsTarget::ToyotaCorolla2022) => ProfileDescriptor {
            key: "toyota-corolla-2022-tpms",
            make: Some("Toyota"),
            model: Some("Corolla"),
            year: Some(2022),
            module_name: "TPMS control module",
            route: Route { tx: 0x750, rx: 0x758, addressing: Addressing::Extended(0x2a), bitrate: Some(500_000) },
            evidence: Evidence::CrossVehicleReference,
            operations: TOYOTA_OPS,
            captured_part_numbers: &[],
        },
        Profile::HyundaiKiaReference => ProfileDescriptor {
            key: "hyundai-kia-tpms-reference",
            make: None,
            model: None,
            year: None,
            module_name: "TPMS control module",
            route: Route { tx: 0x7d6, rx: 0x7de, addressing: Addressing::Normal, bitrate: Some(500_000) },
            evidence: Evidence::ResearchCandidate,
            operations: HYUNDAI_REFERENCE_OPS,
            captured_part_numbers: &[],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_descriptor_records_only_observed_module_identity_and_route() {
        let d = descriptor(Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm));
        assert_eq!(d.key, "jeep-compass-2014-wcm");
        assert_eq!((d.route.tx, d.route.rx, d.route.bitrate), (0x600, 0x500, Some(500_000)));
        assert_eq!(d.evidence, Evidence::VehicleCapture);
        assert!(d.identifies_part_number("05026218AQ"));
        assert!(!d.identifies_part_number("UNKNOWN"));
        assert!(d.supports(Read::RoadPressures));
        assert!(!d.supports(Read::SensorIds));
    }

    #[test]
    fn module_part_number_selects_only_an_exact_known_profile() {
        assert_eq!(
            identify_by_part_number("05026218AQ"),
            Some(Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm))
        );
        assert_eq!(identify_by_part_number("05026218A"), None);
        assert_eq!(identify_by_part_number("UNKNOWN"), None);
    }

    #[test]
    fn references_are_not_mislabeled_as_vehicle_captures() {
        let gc = descriptor(Profile::Vehicle(TpmsTarget::JeepGrandCherokee2005Wcm));
        let toyota = descriptor(Profile::Vehicle(TpmsTarget::ToyotaCorolla2022));
        let hk = descriptor(Profile::HyundaiKiaReference);
        assert_eq!(gc.evidence, Evidence::CrossVehicleReference);
        assert_eq!(toyota.evidence, Evidence::CrossVehicleReference);
        assert_eq!(hk.evidence, Evidence::ResearchCandidate);
    }
}
