//! OBD-only tire pressure monitoring service support.
//! Offline profiles and codecs do not generate diagnostic traffic.

pub mod access;
pub mod catalog;
pub mod model;
pub mod manufacturers;
mod profiles;
pub mod protocol;
pub mod registration;
// Preserve the original public import path while sharing the implementation.
pub use crate::diagnostics::transport;

pub use profiles::{identify_target, TpmsTarget};

/// Planned diagnostic operations; none are executable in this phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TpmsOperation {
    DetectModule,
    ReadSensorIds,
    ReadPressures,
    ReadSensorStatus,
    ReadTroubleCodes,
    ClearTroubleCodes,
    Relearn,
    RegisterSensorIds,
}

impl TpmsOperation {
    pub fn is_state_changing(self) -> bool {
        matches!(
            self,
            Self::ClearTroubleCodes | Self::Relearn | Self::RegisterSensorIds
        )
    }
}

/// A candidate vehicle is not proof of module accessibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TpmsAvailability {
    UnsupportedVehicle,
    UnverifiedTransport,
    WritesDisabled,
}

/// Offline profiles expose no executable live operations. Reads require a verified
/// transport and module profile; writes require separate validation.
pub fn availability(
    target: Option<TpmsTarget>,
    operation: TpmsOperation,
) -> TpmsAvailability {
    match target {
        None => TpmsAvailability::UnsupportedVehicle,
        Some(_) if operation.is_state_changing() => TpmsAvailability::WritesDisabled,
        Some(_) => TpmsAvailability::UnverifiedTransport,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_does_not_enable_reads_or_writes() {
        let target = identify_target("Jeep", "Compass", 2014);
        assert!(target.is_some());
        for operation in [
            TpmsOperation::DetectModule,
            TpmsOperation::ReadSensorIds,
            TpmsOperation::ReadPressures,
            TpmsOperation::ReadSensorStatus,
            TpmsOperation::ReadTroubleCodes,
        ] {
            assert!(!operation.is_state_changing());
            assert_eq!(
                availability(target, operation),
                TpmsAvailability::UnverifiedTransport
            );
        }
        for operation in [
            TpmsOperation::ClearTroubleCodes,
            TpmsOperation::Relearn,
            TpmsOperation::RegisterSensorIds,
        ] {
            assert!(operation.is_state_changing());
            assert_eq!(
                availability(target, operation),
                TpmsAvailability::WritesDisabled
            );
        }
    }

    #[test]
    fn unknown_vehicle_cannot_enable_operations() {
        assert_eq!(
            availability(None, TpmsOperation::DetectModule),
            TpmsAvailability::UnsupportedVehicle
        );
        assert_eq!(
            availability(None, TpmsOperation::Relearn),
            TpmsAvailability::UnsupportedVehicle
        );
    }
}
