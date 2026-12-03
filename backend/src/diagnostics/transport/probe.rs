//! One-shot, explicitly experimental reference identification/pressure probes. Not a general
//! command console. No write, security access, session or clear request.
//! Uses only fixed protocol 6 (diagnostic CAN, 11-bit, 500 kbps).
//! The owner closes the connection after any attempted exchange.

use super::{exchange_capture, parse_protocol, parse_version, reply_line, PollPause, TransportError, SERIAL_TIMEOUT};
use crate::{OBD, PAUSE_OBD_COUNT, service::tpms::{
    manufacturers::chrysler::{decode_road_pressures, ReadMode, REFERENCE_RESPONSE_ID},
    protocol::normal_single_frame, TpmsTarget,
}};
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
}

impl ProbeKind {
    fn command(self) -> &'static str {
        match self {
            Self::Identification => IDENTIFICATION_REQUEST,
            Self::Pressure => PRESSURE_REQUEST,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Identification => "Identification",
            Self::Pressure => "Pressure",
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
}
const SETUP: &[&str] = &[
    "ATE0", "ATL0", "ATH1", "ATS1", "ATD0", "ATCEA", "ATR1",
    "ATCAF0", "ATCFC0", "ATAT0", "ATST64", "ATSH600", "ATCRA500",
];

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

/// Parse exactly one header-bearing, space-separated classical CAN frame.
/// Reject ambiguous or mixed adapter replies; the transcript remains available.
fn reference_frame(response: &str, command: &str) -> Option<Vec<u8>> {
    let mut lines = response.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty());
    let mut line = lines.next()?;
    if line.eq_ignore_ascii_case(command) {
        line = lines.next()?;
    }
    if lines.next().is_some() { return None; }
    let mut tokens = line.split_whitespace();
    let header = tokens.next()?;
    if header.len() != 3 || !header.bytes().all(|b| b.is_ascii_hexdigit())
        || u32::from_str_radix(header, 16).ok()? != REFERENCE_RESPONSE_ID { return None; }
    let mut data = Vec::new();
    for token in tokens {
        if token.len() != 2 || !token.bytes().all(|b| b.is_ascii_hexdigit())
            || data.len() >= 8 { return None; }
        data.push(u8::from_str_radix(token, 16).ok()?);
    }
    Some(data)
}

fn candidate_pressures(response: &str) -> Option<[u8; 4]> {
    let data = reference_frame(response, PRESSURE_REQUEST)?;
    let pdu = normal_single_frame(REFERENCE_RESPONSE_ID, REFERENCE_RESPONSE_ID, &data).ok()?;
    let decoded = decode_road_pressures(TpmsTarget::JeepCompass2014Wcm,
        ReadMode::ExperimentalCompass, REFERENCE_RESPONSE_ID, pdu).ok()?;
    Some(decoded.map(|sample| sample.raw_psi))
}

/// Capture a single-frame reply or only the first frame of an ISO-TP
/// identification response. We intentionally do not send flow control,
/// retry, decode a part number, or issue a second ECU request here.
fn observe_identification(response: &str) -> Option<IdentificationObservation> {
    let data = reference_frame(response, IDENTIFICATION_REQUEST)?;
    let (declared, pdu, complete) = match data.first()? >> 4 {
        0 => {
            let pdu = normal_single_frame(REFERENCE_RESPONSE_ID, REFERENCE_RESPONSE_ID, &data).ok()?;
            (pdu.len(), pdu, true)
        }
        1 if data.len() == 8 => {
            let declared = (usize::from(data[0] & 0x0f) << 8) | usize::from(data[1]);
            if declared <= 7 { return None; }
            (declared, &data[2..], false)
        }
        _ => return None,
    };
    if !pdu.starts_with(&[0x5a, 0x87]) || pdu.len() <= 2 { return None; }
    Some(IdentificationObservation {
        declared_pdu_length: declared,
        captured_pdu_hex: pdu.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
        complete,
    })
}

fn run_probe<F>(kind: ProbeKind, mut exchange: F) -> ProbeTrace
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    let mut trace = ProbeTrace {
        entries: Vec::new(), outcome: String::new(), protocol: None,
        candidate_pressures_psi: None, identification: None,
        probe: kind.name(), reconnect_required: true,
    };
    let result = (|| {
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
        if fixed_can(&query(&mut trace, &mut exchange, "ATDPN")?)? != protocol {
            return Err(TransportError::InvalidConfiguration);
        }
        let response = query(&mut trace, &mut exchange, kind.command())?;
        match kind {
            ProbeKind::Identification => trace.identification = observe_identification(&response),
            ProbeKind::Pressure => trace.candidate_pressures_psi = candidate_pressures(&response),
        }
        Ok(())
    })();
    trace.outcome = match result {
        Ok(()) if trace.identification.as_ref().is_some_and(|i| i.complete) =>
            "Matching identification reply captured; WCM identity NOT verified.".into(),
        Ok(()) if trace.identification.is_some() =>
            "Matching first identification frame captured; incomplete ISO-TP response. No flow control sent; WCM identity NOT verified.".into(),
        Ok(()) if trace.candidate_pressures_psi.is_some() =>
            "Matching reference-layout reply; module identity and pressure interpretation NOT verified.".into(),
        Ok(()) => "Raw reply captured. No verified pressure data; no response does not prove absence of TPMS.".into(),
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
    fn identification_captures_only_first_frame_and_stops() {
        let trace = run_probe(ProbeKind::Identification, |cmd, raw| {
            raw.extend_from_slice(reply(cmd, "6").as_bytes()); Ok(())
        });
        let ident = trace.identification.unwrap();
        assert_eq!(ident.declared_pdu_length, 16);
        assert_eq!(ident.captured_pdu_hex, "5A 87 01 02 03 04");
        assert!(!ident.complete);
        assert_eq!(trace.entries.last().unwrap().command, IDENTIFICATION_REQUEST);
        assert_eq!(trace.entries.iter().filter(|e| !e.command.starts_with("AT")).count(), 1);
        assert!(trace.candidate_pressures_psi.is_none());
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
