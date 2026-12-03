//! Research targets for future verified manufacturer-specific profiles.
//! No ECU addresses or diagnostic payloads are assumed here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TpmsTarget {
    JeepCompass2014Wcm,
    JeepGrandCherokee2005Wcm,
    ToyotaChr2023,
    ToyotaCorolla2022,
}

impl TpmsTarget {
    pub fn module_name(self) -> &'static str {
        match self {
            Self::JeepCompass2014Wcm | Self::JeepGrandCherokee2005Wcm => {
                "Wireless Control Module (WCM)"
            }
            Self::ToyotaChr2023 | Self::ToyotaCorolla2022 => "TPMS control module",
        }
    }
}

/// Accept only the documented research candidates. Unknown or ambiguous decoded
/// make/model/year values do not establish eligibility.
pub fn identify_target(make: &str, model: &str, year: i32) -> Option<TpmsTarget> {
    if year == 2014
        && make.trim().eq_ignore_ascii_case("Jeep")
        && model.trim().eq_ignore_ascii_case("Compass")
    {
        Some(TpmsTarget::JeepCompass2014Wcm)
    } else if year == 2005
        && make.trim().eq_ignore_ascii_case("Jeep")
        && model.trim().eq_ignore_ascii_case("Grand Cherokee")
    {
        // Candidate only: the reference is a WH 3.0 CRD, not every 2005 variant.
        Some(TpmsTarget::JeepGrandCherokee2005Wcm)
    } else if make.trim().eq_ignore_ascii_case("Toyota") {
        match year {
            2023 if model.trim().eq_ignore_ascii_case("C-HR") => {
                Some(TpmsTarget::ToyotaChr2023)
            }
            2022 if model.trim().eq_ignore_ascii_case("Corolla") => {
                Some(TpmsTarget::ToyotaCorolla2022)
            }
            _ => None,
        }
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_initial_target() {
        let target = identify_target(" JEEP ", "compass", 2014).unwrap();
        assert_eq!(target, TpmsTarget::JeepCompass2014Wcm);
        assert_eq!(target.module_name(), "Wireless Control Module (WCM)");
    }

    #[test]
    fn recognizes_reference_toyotas_without_enabling_live_operations() {
        use super::super::{availability, TpmsAvailability, TpmsOperation};
        for (model, year, expected) in [
            ("C-HR", 2023, TpmsTarget::ToyotaChr2023),
            ("Corolla", 2022, TpmsTarget::ToyotaCorolla2022),
        ] {
            let target = identify_target("TOYOTA", model, year);
            assert_eq!(target, Some(expected));
            assert_eq!(availability(target, TpmsOperation::ReadSensorIds),
                TpmsAvailability::UnverifiedTransport);
            assert_eq!(availability(target, TpmsOperation::RegisterSensorIds),
                TpmsAvailability::WritesDisabled);
        }
        assert_eq!(identify_target("Toyota", "Corolla", 2023), None);
    }

    #[test]
    fn grand_cherokee_is_only_a_candidate() {
        use super::super::{availability, TpmsAvailability, TpmsOperation};
        let target = identify_target("Jeep", "Grand Cherokee", 2005);
        assert_eq!(target, Some(TpmsTarget::JeepGrandCherokee2005Wcm));
        assert_eq!(availability(target, TpmsOperation::ReadPressures),
            TpmsAvailability::UnverifiedTransport);
        assert_eq!(availability(target, TpmsOperation::Relearn),
            TpmsAvailability::WritesDisabled);
        assert_eq!(identify_target("Jeep", "Grand Cherokee", 2014), None);
    }

    #[test]
    fn rejects_other_vehicles_and_incomplete_identity() {
        for (make, model, year) in [
            ("Dodge", "Compass", 2014),
            ("Jeep", "Patriot", 2014),
            ("Jeep", "Compass", 2015),
            ("", "Compass", 2014),
            ("Jeep", "", 2014),
            ("Jeep", "Compass", 0),
        ] {
            assert_eq!(identify_target(make, model, year), None);
        }
    }
}
