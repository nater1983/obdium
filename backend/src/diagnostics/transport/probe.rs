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
    pub module_part_number: Option<String>,
    pub additional_reads: Vec<AdditionalRead>,
    pub decode_error: Option<String>,
    pub probe: &'static str,
    pub reconnect_required: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdditionalRead {
    operation: String,
    observation: Option<Observation>,
    error: Option<String>,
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
        candidate_pressures_psi: None, identification: None, observation: None, module_part_number: None, additional_reads: Vec::new(), decode_error: None,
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


/// One user-initiated scan on the active connection. No arbitrary bus scan.
pub fn scan_live(obd: &Mutex<OBD>) -> Result<ProbeTrace, String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if RUNNING.swap(true, Ordering::AcqRel) {
        return Err("TPMS scan already running".into());
    }
    struct ScanGuard;
    impl Drop for ScanGuard {
        fn drop(&mut self) { RUNNING.store(false, Ordering::Release); }
    }
    let _running = ScanGuard;
    let _pause = PollPause::new(&PAUSE_OBD_COUNT);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    let mut guard = loop {
        match obd.try_lock() {
            Ok(g) => break g,
            Err(TryLockError::WouldBlock) if std::time::Instant::now() < deadline =>
                std::thread::sleep(std::time::Duration::from_millis(25)),
            Err(e) => return Err(format!("Adapter unavailable: {e:?}")),
        }
    };
    guard.scan_tpms_adapter()
}

fn expect_ok<F>(trace: &mut ProbeTrace, exchange: &mut F, command: &str) -> Result<(), TransportError>
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    let response = query(trace, exchange, command)?;
    if reply_line(&response, command)? != "OK" { return Err(TransportError::UnexpectedReply); }
    Ok(())
}

fn restore_dashboard<F>(trace: &mut ProbeTrace, exchange: &mut F, automatic: bool) -> Result<(), TransportError>
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    // Re-establish OBDium's normal configuration, not arbitrary custom
    // terminal settings. Try Protocol does not save a new protocol.
    expect_ok(trace, exchange, "ATD")?;
    expect_ok(trace, exchange, if automatic { "ATTPA6" } else { "ATTP6" })?;
    for command in ["ATE0", "ATL0", "ATH1", "ATS1", "ATD0", "ATCEA", "ATR1",
        "ATCAF1", "ATCFC1", "ATFCSM0", "ATSH7DF", "ATCRA", "ATAT1", "ATNL"] {
        expect_ok(trace, exchange, command)?;
    }
    let reply = query(trace, exchange, "0100")?.replace("SEARCHING...", "");
    let frames = parse_frames(&reply, "0100")?;
    if !frames.iter().any(|f| (0x7e8..=0x7ef).contains(&f.sender) &&
        normal_single_frame(f.sender, f.sender, &f.data)
            .is_ok_and(|p| p.len() == 6 && p.starts_with(&[0x41, 0x00]))) {
        return Err(TransportError::UnexpectedReply);
    }
    let (p, auto) = parse_protocol(&query(trace, exchange, "ATDPN")?)?;
    if p != 6 || auto != automatic { return Err(TransportError::InvalidConfiguration); }
    Ok(())
}

// Match the part-number field and complete response length from the live
// 2014 Compass capture. Other metadata bytes need not remain constant.
// This identifies the observed variant, not every WCM or its sensor layout.
const CAPTURED_PART: &str = "05026218AQ";

fn matches_captured_module(ident: &IdentificationObservation) -> bool {
    ident.complete && ident.declared_pdu_length == 22
        && ident.captured_pdu_hex.starts_with("5A 87 ")
        && ident.captured_pdu_hex.split_whitespace().count() == 22
        && ident.captured_pdu_hex.split_whitespace().skip(12)
            .eq(["30", "35", "30", "32", "36", "32", "31", "38", "41", "51"])
}

fn additional_read<F>(trace: &mut ProbeTrace, exchange: &mut F, operation: Read, name: String)
    -> Result<(), TransportError>
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    use crate::service::tpms::{access::AccessError, protocol::ProtocolError};
    let plan = ReadPlan::new(Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), operation)
        .map_err(|_| TransportError::InvalidConfiguration)?;
    let command = plan.request_frame().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join("");
    let mut read = AdditionalRead { operation: name, observation: None, error: None };
    let response = match query(trace, exchange, &command) {
        Ok(r) => r,
        Err(e) => {
            read.error = Some(format!("{e:?}"));
            trace.additional_reads.push(read);
            return Err(e);
        }
    };
    let result = if reply_line(&response, &command).ok() == Some("NO DATA") {
        read.error = Some("NO DATA".into());
        Ok(())
    } else {
        match parse_frames(&response, &command) {
            Ok(frames) => {
                let refs: Vec<_> = frames.iter().map(|f| (f.sender, f.data.as_slice())).collect();
                match plan.decode(&refs) {
                    Ok(o) => { read.observation = Some(o); Ok(()) }
                    Err(e) => {
                        read.error = Some(format!("{e:?}"));
                        // Terminal unsupported replies are not sensor values.
                        // Response pending, bad sender, sequence or payload
                        // stops the additional sequence without retry.
                        if matches!(e, AccessError::Protocol(ProtocolError::NegativeResponse { code: 0x11 | 0x12 | 0x31, .. })) {
                            Ok(())
                        } else {
                            Err(TransportError::UnexpectedReply)
                        }
                    }
                }
            }
            Err(e) => { read.error = Some(format!("{e:?}")); Err(e) }
        }
    };
    trace.additional_reads.push(read);
    result
}

fn run_live_scan<F>(mut exchange: F) -> ProbeTrace
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    let mut trace = ProbeTrace {
        entries: Vec::new(), outcome: String::new(), protocol: None,
        candidate_pressures_psi: None, identification: None, observation: None, module_part_number: None, additional_reads: Vec::new(),
        decode_error: None, probe: "Live TPMS scan", reconnect_required: false,
    };
    // Use the negotiated protocol, including A6. No ATI or adapter reset.
    let (protocol, automatic) = match query(&mut trace, &mut exchange, "ATDPN")
        .and_then(|r| parse_protocol(&r)) {
        Ok(p) => p,
        Err(e) => {
            trace.reconnect_required = true;
            trace.outcome = format!("Adapter protocol query failed: {e:?}");
            return trace;
        }
    };
    trace.protocol = Some(protocol);
    if protocol != 6 {
        trace.outcome = "Negotiated protocol is not supported by the experimental Compass route. No TPMS request sent.".into();
        return trace;
    }
    let result = (|| {
        if automatic { expect_ok(&mut trace, &mut exchange, "ATTP6")?; }
        fixed_can(&query(&mut trace, &mut exchange, "ATDPN")?)?;
        for command in SETUP { expect_ok(&mut trace, &mut exchange, command)?; }

        // Prioritize the requested tire pressures. No multi-frame flow control
        // is required for this six-byte reference PDU.
        let pressure = query(&mut trace, &mut exchange, PRESSURE_REQUEST)?;
        let plan = ReadPlan::new(Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), Read::RoadPressures)
            .map_err(|_| TransportError::InvalidConfiguration)?;
        match parse_frames(&pressure, PRESSURE_REQUEST) {
            Ok(frames) => {
                let refs: Vec<_> = frames.iter().map(|f| (f.sender, f.data.as_slice())).collect();
                match plan.decode(&refs) {
                    Ok(observation) => {
                        trace.candidate_pressures_psi = candidate_pressures(&pressure);
                        trace.observation = Some(observation);
                    }
                    Err(e) => trace.decode_error = Some(format!("{e:?}")),
                }
            }
            Err(e) => trace.decode_error = Some(format!("{e:?}")),
        }
        // Only a matched pressure record, or an exact NO DATA prompt, permits
        // the second allowlisted read. Never continue after an unknown reply.
        if trace.observation.is_none() &&
            reply_line(&pressure, PRESSURE_REQUEST).ok() != Some("NO DATA") {
            return Err(TransportError::UnexpectedReply);
        }
        for command in IDENTIFICATION_FLOW { expect_ok(&mut trace, &mut exchange, command)?; }
        let ident = query(&mut trace, &mut exchange, IDENTIFICATION_REQUEST)?;
        trace.identification = observe_identification(&ident);
        if trace.identification.as_ref().is_some_and(matches_captured_module) {
            trace.module_part_number = Some(CAPTURED_PART.into());
            // Preserve the working pressure scan. Additional commands are
            // reference reads, not verified interpretations on this vehicle.
            for slot in 1..=4 {
                additional_read(&mut trace, &mut exchange, Read::Sensor(slot), format!("Sensor slot {slot}"))?;
                additional_read(&mut trace, &mut exchange, Read::SensorDiagnostic(slot), format!("Slot {slot} diagnostics"))?;
            }
            additional_read(&mut trace, &mut exchange, Read::TroubleCodes, "Module trouble codes".into())?;
        }
        Ok(())
    })();
    trace.outcome = if trace.candidate_pressures_psi.is_some() {
        let mut message = if trace.module_part_number.is_some() {
            "Live candidate pressure bytes received; captured module variant recognized.".to_owned()
        } else {
            "Live candidate pressure bytes received; module identity and Compass layout remain unverified.".to_owned()
        };
        if !trace.additional_reads.is_empty() {
            let decoded = trace.additional_reads.iter().filter(|r| r.observation.is_some()).count();
            message.push_str(&format!(" {decoded}/{} additional reads decoded.", trace.additional_reads.len()));
        }
        if let Err(e) = result { message.push_str(&format!(" Additional scan stopped: {e:?}.")); }
        message
    } else {
        match result {
            Ok(()) => "No matching pressure record received; see the live trace.".into(),
            Err(e) => format!("TPMS scan stopped: {e:?}"),
        }
    };
    // Restore only following a complete prompt. Otherwise close the port;
    // never resume ordinary polling on an uncertain stream.
    if trace.entries.last().is_some_and(|e| e.complete) {
        match restore_dashboard(&mut trace, &mut exchange, automatic) {
            Ok(()) => trace.outcome.push_str(" Normal OBD-II communication restored."),
            Err(e) => {
                trace.reconnect_required = true;
                trace.outcome.push_str(&format!(" Restoration failed: {e:?}; reconnect required."));
            }
        }
    } else {
        trace.reconnect_required = true;
        trace.outcome.push_str(" Serial stream unsynchronized; reconnect required.");
    }
    trace
}

pub(crate) fn scan_port(port: &mut dyn SerialPort) -> Result<ProbeTrace, TransportError> {
    let timeout = port.timeout();
    port.set_timeout(SERIAL_TIMEOUT).map_err(super::io_error)?;
    let mut trace = run_live_scan(|command, response| {
        let mut bytes = command.as_bytes().to_vec();
        bytes.push(b'\r');
        exchange_capture(port, &bytes, response)
    });
    if let Err(e) = port.set_timeout(timeout) {
        trace.reconnect_required = true;
        trace.outcome.push_str(&format!(" Serial timeout restoration failed: {e}; reconnect required."));
    }
    Ok(trace)
}

#[cfg(test)]
mod live_scan_tests {
    use super::*;
    fn response(command: &str) -> &'static str {
        match command {
            "ATDPN" => "6\r",
            IDENTIFICATION_REQUEST => "500 04 5A 87 41 42 EE EE EE\r",
            PRESSURE_REQUEST => "500 06 61 3B 21 20 21 1E 00\r",
            "0100" => "7E8 06 41 00 BE 3F A8 13\r",
            _ => "OK\r",
        }
    }
    #[test]
    fn automatic_can_reads_both_and_restores() {
        let mut auto = true;
        let trace = run_live_scan(|cmd, raw| {
            if cmd == "ATTP6" { auto = false; }
            if cmd == "ATTPA6" { auto = true; }
            raw.extend_from_slice(if cmd == "ATDPN" && auto { b"A6\r" } else { response(cmd).as_bytes() });
            Ok(())
        });
        assert_eq!(trace.candidate_pressures_psi, Some([33,32,33,30]));
        assert!(trace.identification.is_some());
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert!(trace.entries.iter().all(|e| e.command != "ATI" && e.command != "ATZ"));
        assert!(trace.entries.iter().any(|e| e.command == "ATTPA6"));
    }
    #[test]
    fn no_pressure_still_captures_identification() {
        let trace = run_live_scan(|cmd, raw| {
            raw.extend_from_slice(if cmd == PRESSURE_REQUEST { b"NO DATA\r" } else { response(cmd).as_bytes() });
            Ok(())
        });
        assert!(trace.candidate_pressures_psi.is_none());
        assert!(trace.identification.is_some());
        assert!(!trace.reconnect_required);
    }
    #[test]
    fn timeout_stops_without_more_traffic() {
        let trace = run_live_scan(|cmd, raw| {
            if cmd == PRESSURE_REQUEST { return Err(TransportError::Timeout); }
            raw.extend_from_slice(response(cmd).as_bytes()); Ok(())
        });
        assert!(trace.reconnect_required);
        assert_eq!(trace.entries.last().unwrap().command, PRESSURE_REQUEST);
    }
    #[test]
    fn restoration_requires_ecu_reply() {
        let trace = run_live_scan(|cmd, raw| {
            raw.extend_from_slice(if cmd == "0100" { b"NO DATA\r" } else { response(cmd).as_bytes() }); Ok(())
        });
        assert!(trace.reconnect_required);
        assert!(trace.candidate_pressures_psi.is_some());
    }
    const CAPTURED_IDENT: &str = "500 10 16 5A 87 03 64 82 56\r500 21 FF 36 0E 32 05 01 30\r500 22 35 30 32 36 32 31 38\r500 23 41 51 00 00 00 00 00\r";

    #[test]
    fn captured_module_enables_only_allowlisted_additional_reads() {
        let trace = run_live_scan(|cmd, raw| {
            raw.extend_from_slice(match cmd {
                IDENTIFICATION_REQUEST => CAPTURED_IDENT,
                PRESSURE_REQUEST => "500 06 61 3B 21 22 22 21 00\r",
                "0221200000000000" => "500 06 61 20 21 55 01 A3 00\r",
                "0221250000000000" => "500 04 61 25 00 00 00 00 00\r",
                "0221210000000000" => "500 03 7F 21 31 00 00 00 00\r",
                "041800FF00000000" => "500 02 58 00 00 00 00 00 00\r",
                _ if cmd.starts_with("0221") => "NO DATA\r",
                _ => response(cmd),
            }.as_bytes()); Ok(())
        });
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.additional_reads.len(), 9);
        assert_eq!(trace.additional_reads.iter().filter(|r| r.observation.is_some()).count(), 3);
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert_eq!(trace.candidate_pressures_psi, Some([33,34,34,33]));
        let commands: Vec<_> = trace.entries.iter().filter(|e| !e.command.starts_with("AT")).map(|e| e.command.as_str()).collect();
        assert_eq!(commands, [PRESSURE_REQUEST, IDENTIFICATION_REQUEST,
            "0221200000000000","0221250000000000","0221210000000000","0221260000000000",
            "0221220000000000","0221270000000000","0221230000000000","0221280000000000",
            "041800FF00000000","0100"]);
    }

    #[test]
    fn unknown_or_incomplete_identification_skips_additional_reads() {
        for ident in ["500 04 5A 87 41 42 EE EE EE\r",
            "500 10 16 5A 87 03 64 82 56\r"] {
            let trace = run_live_scan(|cmd, raw| {
                raw.extend_from_slice(if cmd == IDENTIFICATION_REQUEST { ident } else { response(cmd) }.as_bytes());
                Ok(())
            });
            assert!(trace.additional_reads.is_empty());
            assert!(trace.module_part_number.is_none());
            assert!(!trace.reconnect_required);
        }
    }

    #[test]
    fn pending_extra_response_stops_sequence_and_keeps_pressures() {
        let trace = run_live_scan(|cmd, raw| {
            raw.extend_from_slice(match cmd {
                IDENTIFICATION_REQUEST => CAPTURED_IDENT,
                "0221200000000000" => "500 03 7F 21 78 00 00 00 00\r",
                _ => response(cmd),
            }.as_bytes()); Ok(())
        });
        assert_eq!(trace.additional_reads.len(),1);
        assert!(trace.additional_reads[0].observation.is_none());
        assert!(trace.candidate_pressures_psi.is_some());
        assert!(!trace.entries.iter().any(|e| e.command == "041800FF00000000"));
    }

    #[test]
    fn unsupported_protocol_never_sends_vehicle_request() {
        let trace = run_live_scan(|cmd, raw| {
            assert_eq!(cmd, "ATDPN");
            raw.extend_from_slice(b"8\r"); Ok(())
        });
        assert_eq!(trace.entries.len(), 1);
        assert!(!trace.reconnect_required);
    }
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
