//! One-shot, explicitly experimental reference identification/pressure probes. Not a general
//! command console. No write, security access, session or clear request.
//! Uses only fixed protocol 6 (diagnostic CAN, 11-bit, 500 kbps).
//! The owner closes the connection after any attempted exchange.

use super::{can_text::parse_frames, exchange_capture, parse_protocol, parse_version, reply_line, PollPause, TransportError, SERIAL_TIMEOUT};
use crate::{OBD, PAUSE_OBD_COUNT, service::tpms::{
    manufacturers::chrysler::{decode_road_pressures, ReadMode, REFERENCE_RESPONSE_ID},
    protocol::normal_single_frame, TpmsTarget,
}};
use crate::diagnostics::isotp::reassembly::{reassemble, Addressing};
use crate::service::tpms::access::{Profile, Read, ReadPlan, Observation};
use serde::Serialize;
use serialport::SerialPort;
use std::sync::{Mutex, TryLockError};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceEntry {
    command: String,
    response: String,
    complete: bool,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeTrace {
    pub entries: Vec<TraceEntry>,
    pub outcome: String,
    pub protocol: Option<u8>,
    pub candidate_pressures_psi: Option<[u8; 4]>,
    pub identification: Option<IdentificationObservation>,
    pub observation: Option<Observation>,
    pub decode_error: Option<String>,
    pub probe: &'static str,
    pub reconnect_required: bool,
}

const PRESSURE_REQUEST: &str = "02213B0000000000";
const IDENTIFICATION_REQUEST: &str = "021A870000000000";

/// An allowlisted choice, not a caller-supplied diagnostic payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeKind {
    Identification,
    Pressure,
    Sensor(u8),
    SensorDiagnostic(u8),
    TroubleCodes,
}

impl ProbeKind {
    fn operation(self) -> Read {
        match self {
            Self::Identification => Read::Identification,
            Self::Pressure => Read::RoadPressures,
            Self::Sensor(slot) => Read::Sensor(slot),
            Self::SensorDiagnostic(slot) => Read::SensorDiagnostic(slot),
            Self::TroubleCodes => Read::TroubleCodes,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Identification => "Identification",
            Self::Pressure => "Pressure",
            Self::Sensor(_) => "Individual sensor",
            Self::SensorDiagnostic(_) => "Sensor diagnostics",
            Self::TroubleCodes => "Trouble codes",
        }
    }

}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentificationObservation {
    /// A response to 1A 87, not proof of WCM identity.
    declared_pdu_length: usize,
    captured_pdu_hex: String,
    complete: bool,
    frame_count: usize,
}
const SETUP: &[&str] = &[
    "ATE0", "ATL0", "ATH1", "ATS1", "ATD0", "ATCEA", "ATR1",
    "ATCAF0", "ATCFC0", "ATAT0", "ATST64", "ATSH600", "ATCRA500",
];
// Explicit physical flow-control target, 5 ms separation time. Only
// identification enables adapter-managed flow control after exact filtering.
const IDENTIFICATION_FLOW: &[&str] = &["ATAL", "ATFCSH600", "ATFCSD300005", "ATFCSM1", "ATCFC1"];
const IDENTIFICATION_MAX_PDU: usize = 512;

/// The caller must explicitly confirm the parked 2014 Compass. The
/// experimental profile and the reference CAN IDs are not validated on it.
pub fn compass_pressure_probe(obd: &Mutex<OBD>) -> Result<ProbeTrace, TransportError> {
    compass_probe(obd, ProbeKind::Pressure)
}

pub fn compass_probe(obd: &Mutex<OBD>, kind: ProbeKind) -> Result<ProbeTrace, TransportError> {
    let _pause = PollPause::new(&PAUSE_OBD_COUNT);
    let mut guard = match obd.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => return Err(TransportError::Busy),
        Err(TryLockError::Poisoned(_)) => return Err(TransportError::Poisoned),
    };
    guard.probe_compass_adapter(kind)
}

fn query<F>(trace: &mut ProbeTrace, exchange: &mut F, command: &str) -> Result<String, TransportError>
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    let mut raw = Vec::new();
    let result = exchange(command, &mut raw);
    let response = String::from_utf8_lossy(&raw).into_owned();
    trace.entries.push(TraceEntry {
        command: command.to_owned(),
        response: response.clone(),
        complete: result.is_ok(),
        error: result.as_ref().err().map(|e| format!("{e:?}")),
    });
    result.map(|()| response)
}

fn fixed_can(response: &str) -> Result<u8, TransportError> {
    let (protocol, automatic) = parse_protocol(response)?;
    if automatic || protocol != 6 {
        return Err(TransportError::InvalidConfiguration);
    }
    Ok(protocol)
}

fn candidate_pressures(response: &str) -> Option<[u8; 4]> {
    let frames = parse_frames(response, PRESSURE_REQUEST).ok()?;
    if frames.len() != 1 { return None; }
    let frame = &frames[0];
    let pdu = normal_single_frame(frame.sender, REFERENCE_RESPONSE_ID, &frame.data).ok()?;
    let decoded = decode_road_pressures(TpmsTarget::JeepCompass2014Wcm,
        ReadMode::ExperimentalCompass, frame.sender, pdu).ok()?;
    Some(decoded.map(|sample| sample.raw_psi))
}

/// Reassemble only one identification response. Retain valid incomplete
/// prefixes, never infer a module identity or part number from the bytes.
fn observe_identification(response: &str) -> Option<IdentificationObservation> {
    let frames = parse_frames(response, IDENTIFICATION_REQUEST).ok()?;
    let frame_refs: Vec<_> = frames.iter().map(|f| (f.sender, f.data.as_slice())).collect();
    let assembly = reassemble(&frame_refs, REFERENCE_RESPONSE_ID, Addressing::Normal,
        IDENTIFICATION_MAX_PDU).ok()?;
    if !assembly.payload.starts_with(&[0x5a, 0x87]) || assembly.payload.len() <= 2 { return None; }
    Some(IdentificationObservation {
        declared_pdu_length: assembly.declared_length,
        captured_pdu_hex: assembly.payload.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
        complete: assembly.is_complete(),
        frame_count: frames.len(),
    })
}

fn run_probe<F>(kind: ProbeKind, mut exchange: F) -> ProbeTrace
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    let mut trace = ProbeTrace {
        entries: Vec::new(), outcome: String::new(), protocol: None,
        candidate_pressures_psi: None, identification: None, observation: None, decode_error: None,
        probe: kind.name(), reconnect_required: true,
    };
    let result = (|| {
        let plan = ReadPlan::new(Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), kind.operation())
            .map_err(|_| TransportError::InvalidConfiguration)?;
        let command = plan.request_frame().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join("");
        parse_version(&query(&mut trace, &mut exchange, "ATI")?)?;
        let protocol = fixed_can(&query(&mut trace, &mut exchange, "ATDPN")?)?;
        trace.protocol = Some(protocol);
        // Reset adapter only, not ECU. Recheck that fixed protocol survived.
        let reset = query(&mut trace, &mut exchange, "ATZ")?;
        parse_version(reply_line(&reset, "ATZ")?)?;
        if fixed_can(&query(&mut trace, &mut exchange, "ATDPN")?)? != protocol {
            return Err(TransportError::InvalidConfiguration);
        }
        for command in SETUP {
            let response = query(&mut trace, &mut exchange, command)?;
            if reply_line(&response, command)? != "OK" {
                return Err(TransportError::UnexpectedReply);
            }
        }
        if matches!(kind, ProbeKind::Identification | ProbeKind::TroubleCodes) {
            for command in IDENTIFICATION_FLOW {
                let response = query(&mut trace, &mut exchange, command)?;
                if reply_line(&response, command)? != "OK" {
                    return Err(TransportError::UnexpectedReply);
                }
            }
        }
        if fixed_can(&query(&mut trace, &mut exchange, "ATDPN")?)? != protocol {
            return Err(TransportError::InvalidConfiguration);
        }
        let response = query(&mut trace, &mut exchange, &command)?;
        match kind {
            ProbeKind::Identification => trace.identification = observe_identification(&response),
            ProbeKind::Pressure => trace.candidate_pressures_psi = candidate_pressures(&response),
            _ => (),
        }
        match parse_frames(&response, &command) {
            Ok(frames) => {
                let refs: Vec<_> = frames.iter().map(|f| (f.sender, f.data.as_slice())).collect();
                match plan.decode(&refs) {
                    Ok(observation) => trace.observation = Some(observation),
                    Err(err) => trace.decode_error = Some(format!("{err:?}")),
                }
            }
            Err(err) => trace.decode_error = Some(format!("{err:?}")),
        }
        Ok(())
    })();
    trace.outcome = match result {
        Ok(()) if trace.identification.as_ref().is_some_and(|i| i.complete) =>
            "Matching identification reply captured; WCM identity NOT verified.".into(),
        Ok(()) if trace.identification.is_some() =>
            "Matching identification prefix captured; incomplete ISO-TP response. WCM identity NOT verified.".into(),
        Ok(()) if trace.candidate_pressures_psi.is_some() =>
            "Matching reference-layout reply; module identity and pressure interpretation NOT verified.".into(),
        Ok(()) if trace.observation.is_some() => "Matching experimental read decoded; vehicle layout and module identity NOT verified.".into(),
        Ok(()) => "Raw reply captured. No validated TPMS observation; no response does not prove absence of TPMS.".into(),
        Err(e) => format!("Probe stopped: {e:?}. Fixed CAN protocol 6 (500 kbps) is required; inspect the transcript."),
    };
    trace
}

pub(crate) fn probe_port(port: &mut dyn SerialPort, kind: ProbeKind) -> Result<ProbeTrace, TransportError> {
    port.set_timeout(SERIAL_TIMEOUT).map_err(super::io_error)?;
    Ok(run_probe(kind, |command, response| {
        let mut bytes = command.as_bytes().to_vec();
        bytes.push(b'\r');
        exchange_capture(port, &bytes, response)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(command: &str, protocol: &str) -> &'static str {
        match command {
            "ATI" | "ATZ" => "ELM327 v1.5\r",
            "ATDPN" => match protocol { "6" => "6\r", "8" => "8\r", _ => "A6\r" },
            IDENTIFICATION_REQUEST => "500 10 10 5A 87 01 02 03 04\r",
            PRESSURE_REQUEST => "500 06 61 3B 21 20 21 1E 00\r",
            _ => "OK\r",
        }
    }

    #[test]
    fn captures_one_read_and_candidate_pressure() {
        let trace = run_probe(ProbeKind::Pressure, |cmd, raw| { raw.extend_from_slice(reply(cmd, "6").as_bytes()); Ok(()) });
        assert_eq!(trace.candidate_pressures_psi, Some([33, 32, 33, 30]));
        assert!(trace.reconnect_required);
        assert_eq!(trace.entries.last().unwrap().command, PRESSURE_REQUEST);
        assert_eq!(trace.entries.iter().filter(|e| !e.command.starts_with("AT")).count(), 1);
    }

    #[test]
    fn generic_sensor_and_fault_reads_use_one_allowlisted_request() {
        for (kind, command, response) in [
            (ProbeKind::Sensor(1), "0221200000000000", "500 06 61 20 21 55 01 A3 00\r"),
            (ProbeKind::SensorDiagnostic(1), "0221250000000000", "500 04 61 25 02 01 00 00 00\r"),
            (ProbeKind::TroubleCodes, "041800FF00000000", "500 05 58 01 A1 02 27 00 00\r"),
        ] {
            let trace = run_probe(kind, |cmd, raw| {
                raw.extend_from_slice(if cmd == command { response.as_bytes() } else { reply(cmd, "6").as_bytes() });
                Ok(())
            });
            assert!(trace.observation.is_some(), "{:?}", trace.decode_error);
            assert_eq!(trace.entries.last().unwrap().command, command);
            assert_eq!(trace.entries.iter().filter(|e| !e.command.starts_with("AT")).count(), 1);
        }
        let trace = run_probe(ProbeKind::Sensor(0), |_, _| panic!("invalid slot must not send traffic"));
        assert!(trace.entries.is_empty());
    }

    #[test]
    fn automatic_protocol_stops_before_reset() {
        let trace = run_probe(ProbeKind::Pressure, |cmd, raw| { raw.extend_from_slice(reply(cmd, "A6").as_bytes()); Ok(()) });
        assert_eq!(trace.entries.len(), 2);
        assert!(trace.candidate_pressures_psi.is_none());
    }

    #[test]
    fn rejects_other_fixed_can_protocol() {
        let trace = run_probe(ProbeKind::Pressure, |cmd, raw| {
            raw.extend_from_slice(reply(cmd, "8").as_bytes()); Ok(())
        });
        assert_eq!(trace.entries.len(), 2);
        assert!(trace.candidate_pressures_psi.is_none());
    }

    #[test]
    fn identification_preserves_partial_first_frame_and_stops() {
        let trace = run_probe(ProbeKind::Identification, |cmd, raw| {
            raw.extend_from_slice(reply(cmd, "6").as_bytes()); Ok(())
        });
        let ident = trace.identification.unwrap();
        assert_eq!(ident.declared_pdu_length, 16);
        assert_eq!(ident.captured_pdu_hex, "5A 87 01 02 03 04");
        assert!(!ident.complete);
        assert_eq!(ident.frame_count, 1);
        assert_eq!(trace.entries.last().unwrap().command, IDENTIFICATION_REQUEST);
        assert_eq!(trace.entries.iter().filter(|e| !e.command.starts_with("AT")).count(), 1);
        assert!(trace.candidate_pressures_psi.is_none());
    }

    #[test]
    fn identification_reassembles_complete_reply() {
        let trace = run_probe(ProbeKind::Identification, |cmd, raw| {
            raw.extend_from_slice(if cmd == IDENTIFICATION_REQUEST {
                b"500 10 10 5A 87 01 02 03 04\r500 21 05 06 07 08 09 0A 0B\r500 22 0C 0D 0E EE EE EE EE\r"
            } else { reply(cmd, "6").as_bytes() });
            Ok(())
        });
        let ident = trace.identification.unwrap();
        assert!(ident.complete);
        assert_eq!(ident.frame_count, 3);
        assert_eq!(ident.captured_pdu_hex, "5A 87 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E");
        assert_eq!(trace.entries.iter().filter(|e| !e.command.starts_with("AT")).count(), 1);
        let commands: Vec<_> = trace.entries.iter().map(|e| e.command.as_str()).collect();
        assert!(commands.windows(IDENTIFICATION_FLOW.len()).any(|w| w == IDENTIFICATION_FLOW));
    }

    #[test]
    fn identification_flow_configuration_failure_prevents_read() {
        for failed in IDENTIFICATION_FLOW {
            let trace = run_probe(ProbeKind::Identification, |cmd, raw| {
                raw.extend_from_slice(if cmd == *failed { b"?\r" } else { reply(cmd, "6").as_bytes() });
                Ok(())
            });
            assert_eq!(trace.entries.last().unwrap().command, *failed);
            assert!(trace.entries.iter().all(|e| e.command.starts_with("AT")));
            assert!(trace.identification.is_none());
        }
    }

    #[test]
    fn pressure_never_enables_automatic_flow_control() {
        let trace = run_probe(ProbeKind::Pressure, |cmd, raw| {
            raw.extend_from_slice(reply(cmd, "6").as_bytes()); Ok(())
        });
        assert!(trace.entries.iter().all(|e| !IDENTIFICATION_FLOW.contains(&e.command.as_str())));
    }

    #[test]
    fn identification_single_frame_honors_declared_length() {
        let ident = observe_identification("500 04 5A 87 41 42 EE EE EE").unwrap();
        assert!(ident.complete);
        assert_eq!(ident.declared_pdu_length, 4);
        assert_eq!(ident.captured_pdu_hex, "5A 87 41 42");
    }

    #[test]
    fn rejects_unrelated_or_malformed_identification() {
        for response in [
            "NO DATA", "500 03 7F 1A 31", "501 04 5A 87 41 42",
            "500 10 07 5A 87 01 02 03 04", "500 10 10 5A 87 01",
            "500 04 5A 88 41 42", "500 02 5A 87", "500 04 5A 87 41 42\r500 04 5A 87 41 42",
            "500 12 01 5A 87 01 02 03 04", "500 10 10 5A 87 01 02 03 04\r500 22 05 06",
        ] {
            assert!(observe_identification(response).is_none(), "{response}");
        }
    }

    #[test]
    fn every_failed_setup_stops_before_vehicle_request() {
        for failed in SETUP {
            let trace = run_probe(ProbeKind::Pressure, |cmd, raw| {
                raw.extend_from_slice(if cmd == *failed { b"?\r" } else { reply(cmd, "6").as_bytes() });
                Ok(())
            });
            assert_eq!(trace.entries.last().unwrap().command, *failed);
            assert!(trace.entries.iter().all(|e| e.command.starts_with("AT")));
        }
    }

    #[test]
    fn partial_response_and_timeout_are_retained() {
        let trace = run_probe(ProbeKind::Pressure, |cmd, raw| {
            if cmd == PRESSURE_REQUEST {
                raw.extend_from_slice(b"500 06 61");
                Err(TransportError::Timeout)
            } else { raw.extend_from_slice(reply(cmd, "6").as_bytes()); Ok(()) }
        });
        let last = trace.entries.last().unwrap();
        assert_eq!(last.response, "500 06 61");
        assert!(!last.complete);
        assert!(trace.candidate_pressures_psi.is_none());
    }

    #[test]
    fn never_decodes_negative_wrong_sender_or_multiple_replies() {
        for response in ["NO DATA", "500 03 7F 21 31", "501 06 61 3B 21 20 21 1E",
            "500 06 61 3B 21 20", "500 06 61 3B 21 20 21 1E\r500 06 61 3B 21 20 21 1E"] {
            assert!(candidate_pressures(response).is_none());
        }
    }
}
