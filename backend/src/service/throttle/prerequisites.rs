//! Snapshot observations only. Never authorize a relearn from these checks.
use serde::Serialize;
use super::live::Reading;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prerequisite {
    pub name: &'static str,
    pub state: &'static str,
    pub detail: &'static str,
}

fn check(name: &'static str, state: &'static str, detail: &'static str) -> Prerequisite {
    Prerequisite { name, state, detail }
}

fn value(readings: &[Reading], pid: &str) -> Option<f64> {
    readings.iter().find(|r| r.pid == pid && r.supported == Some(true))
        .and_then(|r| r.value).filter(|v| v.is_finite())
}

fn zero(readings: &[Reading], pid: &str, name: &'static str) -> Prerequisite {
    match value(readings, pid) {
        Some(0.0) => check(name, "observed", "Zero in this scan; recheck before any future operation."),
        Some(_) => check(name, "blocked", "Nonzero measurement."),
        None => check(name, "unknown", "No valid supported measurement."),
    }
}

pub(crate) fn assess(readings: &[Reading]) -> Vec<Prerequisite> {
    let observation = |pid, name| {
        if value(readings, pid).is_some() {
            check(name, "observed", "Measurement available; manufacturer limits not verified.")
        } else {
            check(name, "unknown", "No valid supported measurement.")
        }
    };
    vec![
        zero(readings, "010C", "Engine stopped"),
        zero(readings, "010D", "Vehicle stationary"),
        observation("0142", "Control module voltage"),
        observation("0105", "Coolant temperature"),
        check("Parking brake and ignition", "unknown", "Operator confirmation only; not independently measured."),
        check("Accelerator pedal released", "unknown", "No verified released-pedal baseline."),
        check("PCM identity and calibration", "unknown", "Emissions responder address alone is not module identification."),
        check("ETC fault status", "unknown", "No fault scan included."),
        check("Manufacturer relearn protocol", "blocked", "Not verified; relearn remains disabled."),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(pid: &str, supported: Option<bool>, value: Option<f64>) -> Reading {
        Reading { pid: pid.into(), name: "", unit: "", supported, value }
    }

    #[test]
    fn missing_is_unknown_and_nonzero_blocks() {
        let checks = assess(&[
            reading("010C", Some(true), Some(0.0)),
            reading("010D", Some(true), Some(1.0)),
            reading("0142", Some(false), Some(12.6)),
        ]);
        assert_eq!(checks[0].state, "observed");
        assert_eq!(checks[1].state, "blocked");
        assert_eq!(checks[2].state, "unknown");
        assert_eq!(checks[3].state, "unknown");
        assert_eq!(checks.last().unwrap().state, "blocked");
        assert_eq!(assess(&[])[0].state, "unknown");
    }
}
