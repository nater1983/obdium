//! Offline registration planning and ordered readback comparison.
//! No transport, write payloads, diagnostic sessions, file I/O or authorization.
//! Only the existing typed Toyota legacy reference snapshot is accepted.
//! A matched readback is not proof of RF communication or vehicle identity.

use super::{manufacturers::toyota, TpmsTarget};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanError {
    UnsupportedProfile,
    ProfileMismatch,
    ConfigurationChanged,
    InvalidSlot,
    InvalidReplacementId,
    DuplicateSensorId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredSnapshot {
    target: TpmsTarget,
    ids: Vec<u32>,
}

impl RegisteredSnapshot {
    /// Import the complete, validated main-bank reference snapshot.
    /// The caller must establish the actual vehicle, calibration and bank;
    /// this offline type does not attest live provenance.
    pub fn from_toyota_reference(
        target: TpmsTarget,
        snapshot: &toyota::Snapshot,
    ) -> Result<Self, PlanError> {
        if !matches!(target, TpmsTarget::ToyotaChr2023 | TpmsTarget::ToyotaCorolla2022) {
            return Err(PlanError::UnsupportedProfile);
        }
        Ok(Self {
            target,
            ids: snapshot.ids().iter().map(|id| id.value()).collect(),
        })
    }

    pub fn ids(&self) -> &[u32] {
        &self.ids
    }
}

/// Comparison results only. None authorizes a write or automatic rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readback {
    Unavailable,
    ProfileMismatch,
    MatchesDesired,
    MatchesOriginal,
    Different,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationPlan {
    original: RegisteredSnapshot,
    desired: RegisteredSnapshot,
}

impl RegistrationPlan {
    /// Replace one numbered storage slot, preserving all other IDs and order.
    /// Only C-HR has the inspected legacy registration implementation as a
    /// reference; Corolla is currently a read reference, not a planning target.
    pub fn prepare_replacement(
        expected: &RegisteredSnapshot,
        current: &RegisteredSnapshot,
        slot: usize,
        replacement: u32,
    ) -> Result<Self, PlanError> {
        if expected.target != current.target {
            return Err(PlanError::ProfileMismatch);
        }
        if current.target != TpmsTarget::ToyotaChr2023 {
            return Err(PlanError::UnsupportedProfile);
        }
        if expected != current {
            return Err(PlanError::ConfigurationChanged);
        }
        if !(1..=current.ids.len()).contains(&slot) {
            return Err(PlanError::InvalidSlot);
        }
        // Input is an ID, not a wire field: never silently mask high bits.
        if !(1..0x0fff_ffff).contains(&replacement) {
            return Err(PlanError::InvalidReplacementId);
        }
        if current.ids.iter().enumerate().any(|(i, id)| i != slot - 1 && *id == replacement) {
            return Err(PlanError::DuplicateSensorId);
        }
        let mut desired = current.clone();
        desired.ids[slot - 1] = replacement;
        Ok(Self { original: current.clone(), desired })
    }

    /// In-memory original configuration, for an eventual durable backup.
    pub fn original(&self) -> &RegisteredSnapshot {
        &self.original
    }

    pub fn desired(&self) -> &RegisteredSnapshot {
        &self.desired
    }

    pub fn requires_change(&self) -> bool {
        self.original != self.desired
    }

    /// Recheck the complete ordered original configuration before any future
    /// write. This does not establish a durable backup or live authorization.
    pub fn check_preflight(&self, observed: &RegisteredSnapshot) -> Result<(), PlanError> {
        if observed.target != self.original.target {
            return Err(PlanError::ProfileMismatch);
        }
        if observed != &self.original {
            return Err(PlanError::ConfigurationChanged);
        }
        Ok(())
    }

    pub fn compare_readback(&self, observed: Option<&RegisteredSnapshot>) -> Readback {
        let Some(observed) = observed else { return Readback::Unavailable; };
        if observed.target != self.original.target {
            Readback::ProfileMismatch
        } else if observed == &self.desired {
            Readback::MatchesDesired
        } else if observed == &self.original {
            Readback::MatchesOriginal
        } else {
            Readback::Different
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHR: TpmsTarget = TpmsTarget::ToyotaChr2023;
    const COROLLA: TpmsTarget = TpmsTarget::ToyotaCorolla2022;

    fn snapshot(target: TpmsTarget, ids: &[u32]) -> RegisteredSnapshot {
        let ids: Vec<_> = ids.iter().map(|id| {
            toyota::SensorId::from_data(&id.to_be_bytes()).unwrap()
        }).collect();
        RegisteredSnapshot::from_toyota_reference(
            target, &toyota::Snapshot::new(ids.len(), ids).unwrap()
        ).unwrap()
    }

    #[test]
    fn replaces_only_selected_slot_and_keeps_original() {
        for ids in [&[1, 2, 3, 4][..], &[1, 2, 3, 4, 5][..]] {
            let current = snapshot(CHR, ids);
            let plan = RegistrationPlan::prepare_replacement(&current, &current, 2, 9).unwrap();
            let mut expected = ids.to_vec();
            expected[1] = 9;
            assert_eq!(plan.original().ids(), ids);
            assert_eq!(plan.desired().ids(), expected.as_slice());
            assert!(plan.requires_change());
            assert_eq!(plan.check_preflight(&current), Ok(()));
        }
    }

    #[test]
    fn rejects_invalid_ids_slots_duplicates_and_profile_changes() {
        let current = snapshot(CHR, &[1, 2, 3, 4]);
        let other = snapshot(COROLLA, &[1, 2, 3, 4]);
        for id in [0, 0x0fff_ffff, 0x1000_0000, u32::MAX] {
            assert_eq!(RegistrationPlan::prepare_replacement(&current, &current, 1, id),
                Err(PlanError::InvalidReplacementId));
        }
        for slot in [0, 5, usize::MAX] {
            assert_eq!(RegistrationPlan::prepare_replacement(&current, &current, slot, 9),
                Err(PlanError::InvalidSlot));
        }
        assert_eq!(RegistrationPlan::prepare_replacement(&current, &current, 1, 2),
            Err(PlanError::DuplicateSensorId));
        assert_eq!(RegistrationPlan::prepare_replacement(&current, &other, 1, 9),
            Err(PlanError::ProfileMismatch));
        assert_eq!(RegistrationPlan::prepare_replacement(&other, &other, 1, 9),
            Err(PlanError::UnsupportedProfile));
        let raw = toyota::Snapshot::new(4, (1u32..=4).map(|id|
            toyota::SensorId::from_data(&id.to_be_bytes()).unwrap()).collect()).unwrap();
        assert_eq!(RegisteredSnapshot::from_toyota_reference(TpmsTarget::JeepCompass2014Wcm, &raw),
            Err(PlanError::UnsupportedProfile));
    }

    #[test]
    fn refuses_changed_configuration_and_reports_readback_without_retry() {
        let original = snapshot(CHR, &[1, 2, 3, 4]);
        let changed = snapshot(CHR, &[2, 1, 3, 4]);
        let desired = snapshot(CHR, &[1, 9, 3, 4]);
        let count_changed = snapshot(CHR, &[1, 2, 3, 4, 5]);
        let other = snapshot(COROLLA, &[1, 9, 3, 4]);
        assert_eq!(RegistrationPlan::prepare_replacement(&original, &changed, 2, 9),
            Err(PlanError::ConfigurationChanged));
        let plan = RegistrationPlan::prepare_replacement(&original, &original, 2, 9).unwrap();
        for snapshot in [&changed, &count_changed, &desired] {
            assert_eq!(plan.check_preflight(snapshot), Err(PlanError::ConfigurationChanged));
        }
        assert_eq!(plan.check_preflight(&other), Err(PlanError::ProfileMismatch));
        assert_eq!(plan.compare_readback(None), Readback::Unavailable);
        assert_eq!(plan.compare_readback(Some(&original)), Readback::MatchesOriginal);
        assert_eq!(plan.compare_readback(Some(&desired)), Readback::MatchesDesired);
        assert_eq!(plan.compare_readback(Some(&changed)), Readback::Different);
        assert_eq!(plan.compare_readback(Some(&count_changed)), Readback::Different);
        assert_eq!(plan.compare_readback(Some(&other)), Readback::ProfileMismatch);
    }

    #[test]
    fn unchanged_replacement_is_no_op() {
        let current = snapshot(CHR, &[1, 2, 3, 4]);
        let plan = RegistrationPlan::prepare_replacement(&current, &current, 2, 2).unwrap();
        assert!(!plan.requires_change());
        assert_eq!(plan.original(), plan.desired());
        assert_eq!(plan.compare_readback(Some(&current)), Readback::MatchesDesired);
    }
}
