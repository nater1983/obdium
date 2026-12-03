//! Research targets for future verified manufacturer-specific profiles.
//! No ECU addresses or diagnostic payloads are assumed here.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TpmsTarget {
    JeepCompass2014Wcm,
}

impl TpmsTarget {
    pub fn module_name(self) -> &'static str {
        match self {
            Self::JeepCompass2014Wcm => "Wireless Control Module (WCM)",
        }
    }
}

/// Accept only the initial research target. Unknown or ambiguous decoded
/// make/model/year values do not establish eligibility.
pub fn identify_target(make: &str, model: &str, year: i32) -> Option<TpmsTarget> {
    if year == 2014
        && make.trim().eq_ignore_ascii_case("Jeep")
        && model.trim().eq_ignore_ascii_case("Compass")
    {
        Some(TpmsTarget::JeepCompass2014Wcm)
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
