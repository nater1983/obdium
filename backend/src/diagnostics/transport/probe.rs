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
use crate::service::tpms::access::{Profile, Read, ReadPlan, Observation, ReadResult};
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
    /// Part number parsed from the complete identification reply, even if unknown.
    pub identified_part_number: Option<String>,
    /// Metadata selected by an exact catalog match.
    pub module_name: Option<String>,
    pub profile_key: Option<String>,
    pub module_verified: bool,
    pub additional_reads: Vec<AdditionalRead>,
    /// Agreement of raw pressure bytes, not verification of PSI or wheel position.
    pub pressure_agreement: [Option<bool>; 4],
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
        candidate_pressures_psi: None, identification: None, observation: None, module_part_number: None, identified_part_number: None, module_name: None, profile_key: None, module_verified: false, additional_reads: Vec::new(), pressure_agreement: [None; 4], decode_error: None,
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
pub fn scan_live(obd: &Mutex<OBD>, research_identifiers: bool) -> Result<ProbeTrace, String> {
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
    guard.scan_tpms_adapter(research_identifiers)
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

fn identification_part_number(ident: &IdentificationObservation) -> Option<String> {
    if !ident.complete || ident.declared_pdu_length != 22 { return None; }
    let bytes: Vec<u8> = ident.captured_pdu_hex.split_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    if bytes.len() != 22 || bytes.get(..2)? != [0x5a, 0x87] { return None; }
    let value = std::str::from_utf8(bytes.get(12..22)?).ok()?;
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric()) { return None; }
    Some(value.to_owned())
}

fn matches_captured_module(ident: &IdentificationObservation) -> bool {
    ident.complete && ident.declared_pdu_length == 22
        && ident.captured_pdu_hex.starts_with("5A 87 ")
        && ident.captured_pdu_hex.split_whitespace().count() == 22
        && ident.captured_pdu_hex.split_whitespace().skip(12)
            .eq(["30", "35", "30", "32", "36", "32", "31", "38", "41", "51"])
}

fn additional_read<F>(trace: &mut ProbeTrace, exchange: &mut F, profile: Profile, operation: Read, name: String)
    -> Result<(), TransportError>
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    use crate::service::tpms::{access::AccessError, protocol::ProtocolError};
    let plan = ReadPlan::new(profile, operation)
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

// Only the captured module's live scan uses this corroboration. Different
// bytes can reflect a measurement update between requests, not a sensor fault.
fn compare_pressure_records(trace: &mut ProbeTrace) {
    if trace.module_part_number.as_deref() != Some(CAPTURED_PART) { return; }
    let Some(aggregate) = trace.candidate_pressures_psi else { return; };
    for read in &mut trace.additional_reads {
        let Some(observation) = read.observation.as_mut() else { continue; };
        let ReadResult::Sensors(sensors) = &mut observation.result else { continue; };
        for sensor in sensors {
            let Some(raw) = sensor.raw_pressure else { continue; };
            if !(1..=4).contains(&sensor.slot) { continue; }
            let i = usize::from(sensor.slot - 1);
            let matches = raw == aggregate[i];
            trace.pressure_agreement[i] = Some(matches);
            // Preserve the aggregate as the displayed candidate. An individual
            // conversion is only provided when the raw bytes corroborate it.
            if matches {
                sensor.pressure_kpa = Some(f64::from(raw) * 6.894757293168);
            }
        }
    }
}

#[cfg(test)]
fn run_live_scan<F>(research_identifiers: bool, mut exchange: F) -> ProbeTrace
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    let mut trace = ProbeTrace {
        entries: Vec::new(), outcome: String::new(), protocol: None,
        candidate_pressures_psi: None, identification: None, observation: None, module_part_number: None, identified_part_number: None, module_name: None, profile_key: None, module_verified: false, additional_reads: Vec::new(), pressure_agreement: [None; 4],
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
        if let Some(ident) = trace.identification.as_ref().filter(|ident| ident.complete) {
            if let Some(part_number) = identification_part_number(ident) {
                trace.identified_part_number = Some(part_number.clone());
                if let Some(profile) = crate::service::tpms::catalog::identify_by_part_number(&part_number) {
                    let descriptor = crate::service::tpms::catalog::descriptor(profile);
                    // The exact captured Compass variant is the only live decoder today.
                    if profile == Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm)
                        && matches_captured_module(ident) {
                        trace.module_part_number = Some(part_number);
                        trace.module_name = Some(descriptor.module_name.to_owned());
                        trace.profile_key = Some(descriptor.key.to_owned());
                        trace.module_verified = true;
                    }
                }
            }
        }
        if trace.module_verified {
            // Preserve the working pressure scan. Additional commands are
            // reference reads, not verified interpretations on this vehicle.
            for slot in 1..=4 {
                additional_read(&mut trace, &mut exchange, Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), Read::Sensor(slot), format!("Sensor slot {slot}"))?;
                additional_read(&mut trace, &mut exchange, Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), Read::SensorDiagnostic(slot), format!("Slot {slot} diagnostics"))?;
            }
            additional_read(&mut trace, &mut exchange, Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), Read::TroubleCodes, "Module trouble codes".into())?;
            if research_identifiers {
                // Related WCM reference, semantics unresolved (possibly not TPMS).
                // No security access, retries or ID registration.
                for slot in 1..=4 {
                    additional_read(&mut trace, &mut exchange, Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm), Read::CandidateIdentifier(slot),
                        format!("Unclassified identifier 0x{:02X}", 0x2f + slot))?;
                }
            }
        }
        Ok(())
    })();
    compare_pressure_records(&mut trace);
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


/// Reassemble an identification response using the selected vehicle profile's
/// route. The parser retains the raw payload; only the catalog may identify it.
fn observe_profile_identification(response: &str, request: &str, route: crate::service::tpms::access::Route) -> Option<IdentificationObservation> {
    let frames = parse_frames(response, request).ok()?;
    let frame_refs: Vec<_> = frames.iter().map(|f| (f.sender, f.data.as_slice())).collect();
    let assembly = reassemble(&frame_refs, route.rx, route.addressing, IDENTIFICATION_MAX_PDU).ok()?;
    if !assembly.payload.starts_with(&[0x5a, 0x87]) || assembly.payload.len() <= 2 { return None; }
    Some(IdentificationObservation {
        declared_pdu_length: assembly.declared_length,
        captured_pdu_hex: assembly.payload.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
        complete: assembly.is_complete(),
        frame_count: frames.len(),
    })
}

/// Profile-driven live scan: identify the module before issuing any
/// profile-specific TPMS data requests.
fn run_profile_scan<F>(vehicle_target: TpmsTarget, research_identifiers: bool, mut exchange: F) -> ProbeTrace
where F: FnMut(&str, &mut Vec<u8>) -> Result<(), TransportError> {
    use crate::service::tpms::catalog::Evidence;
    let mut trace = ProbeTrace {
        entries: Vec::new(), outcome: String::new(), protocol: None,
        candidate_pressures_psi: None, identification: None, observation: None,
        module_part_number: None, identified_part_number: None, module_name: None,
        profile_key: None, module_verified: false, additional_reads: Vec::new(),
        pressure_agreement: [None; 4], decode_error: None,
        probe: "Live TPMS scan", reconnect_required: false,
    };
    let vehicle_profile = Profile::Vehicle(vehicle_target);
    let vehicle_descriptor = crate::service::tpms::catalog::descriptor(vehicle_profile);
    if vehicle_descriptor.evidence != Evidence::VehicleCapture {
        trace.outcome = "This vehicle profile has no validated live module-discovery route. No diagnostic request sent.".into();
        return trace;
    }
    let identification_plan = match ReadPlan::new(vehicle_profile, Read::Identification) {
        Ok(plan) => plan,
        Err(_) => {
            trace.outcome = "The vehicle profile does not define module identification.".into();
            return trace;
        }
    };
    let route = identification_plan.route();
    let request = identification_plan.request_frame().iter()
        .map(|byte| format!("{byte:02X}")).collect::<String>();
    let tx_header = format!("ATSH{:03X}", route.tx);
    let rx_filter = format!("ATCRA{:03X}", route.rx);
    let flow_header = format!("ATFCSH{:03X}", route.tx);

    let (protocol, automatic) = match query(&mut trace, &mut exchange, "ATDPN")
        .and_then(|reply| parse_protocol(&reply)) {
        Ok(value) => value,
        Err(error) => {
            trace.reconnect_required = true;
            trace.outcome = format!("Adapter protocol query failed: {error:?}");
            return trace;
        }
    };
    trace.protocol = Some(protocol);
    if protocol != 6 || route.bitrate != Some(500_000) {
        trace.outcome = "The selected module route requires fixed CAN protocol 6 at 500 kbps. No TPMS request sent.".into();
        return trace;
    }

    let result = (|| {
        if automatic { expect_ok(&mut trace, &mut exchange, "ATTP6")?; }
        fixed_can(&query(&mut trace, &mut exchange, "ATDPN")?)?;
        for command in ["ATE0", "ATL0", "ATH1", "ATS1", "ATD0", "ATCEA", "ATR1",
            "ATCAF0", "ATCFC0", "ATAT0", "ATST64"] {
            expect_ok(&mut trace, &mut exchange, command)?;
        }
        expect_ok(&mut trace, &mut exchange, &tx_header)?;
        expect_ok(&mut trace, &mut exchange, &rx_filter)?;

        // Stage one: ask the vehicle-selected module route who answered.
        for command in ["ATAL", flow_header.as_str(), "ATFCSD300005", "ATFCSM1", "ATCFC1"] {
            expect_ok(&mut trace, &mut exchange, command)?;
        }
        let identification = query(&mut trace, &mut exchange, &request)?;
        trace.identification = observe_profile_identification(&identification, &request, route);
        let ident = trace.identification.as_ref().filter(|value| value.complete)
            .ok_or(TransportError::UnexpectedReply)?;
        let part_number = identification_part_number(ident)
            .ok_or(TransportError::UnexpectedReply)?;
        trace.identified_part_number = Some(part_number.clone());

        // Stage two: resolve the actual responding module, not merely the VIN.
        let module_profile = crate::service::tpms::catalog::identify_by_part_number(&part_number)
            .ok_or(TransportError::InvalidConfiguration)?;
        let module_descriptor = crate::service::tpms::catalog::descriptor(module_profile);
        if module_descriptor.evidence != Evidence::VehicleCapture
            || module_profile != vehicle_profile
            || !module_descriptor.identifies_part_number(&part_number) {
            return Err(TransportError::InvalidConfiguration);
        }
        trace.module_part_number = Some(part_number);
        trace.module_name = Some(module_descriptor.module_name.to_owned());
        trace.profile_key = Some(module_descriptor.key.to_owned());
        trace.module_verified = true;

        // Stage three: only now may profile-specific data requests be sent.
        let pressure_plan = ReadPlan::new(module_profile, Read::RoadPressures)
            .map_err(|_| TransportError::InvalidConfiguration)?;
        let pressure_request = pressure_plan.request_frame().iter()
            .map(|byte| format!("{byte:02X}")).collect::<String>();
        let pressure = query(&mut trace, &mut exchange, &pressure_request)?;
        match parse_frames(&pressure, &pressure_request) {
            Ok(frames) => {
                let refs: Vec<_> = frames.iter().map(|frame| (frame.sender, frame.data.as_slice())).collect();
                match pressure_plan.decode(&refs) {
                    Ok(observation) => {
                        if module_profile == Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm) {
                            trace.candidate_pressures_psi = candidate_pressures(&pressure);
                        }
                        trace.observation = Some(observation);
                    }
                    Err(error) => trace.decode_error = Some(format!("{error:?}")),
                }
            }
            Err(error) => trace.decode_error = Some(format!("{error:?}")),
        }
        if trace.observation.is_none()
            && reply_line(&pressure, &pressure_request).ok() != Some("NO DATA") {
            return Err(TransportError::UnexpectedReply);
        }

        // Additional reads come from the matched profile's operation catalog,
        // not from a vehicle-name switch in the scanner.
        for slot in 1..=5 {
            if module_descriptor.supports(Read::Sensor(slot)) {
                additional_read(&mut trace, &mut exchange, module_profile, Read::Sensor(slot),
                    format!("Sensor slot {slot}"))?;
            }
        }
        for slot in 1..=4 {
            if module_descriptor.supports(Read::SensorDiagnostic(slot)) {
                additional_read(&mut trace, &mut exchange, module_profile, Read::SensorDiagnostic(slot),
                    format!("Slot {slot} diagnostics"))?;
            }
        }
        if module_descriptor.supports(Read::TroubleCodes) {
            additional_read(&mut trace, &mut exchange, module_profile, Read::TroubleCodes,
                "Module trouble codes".into())?;
        }
        if research_identifiers && module_descriptor.supports(Read::CandidateIdentifier(1)) {
            for slot in 1..=4 {
                if module_descriptor.supports(Read::CandidateIdentifier(slot)) {
                    additional_read(&mut trace, &mut exchange, module_profile, Read::CandidateIdentifier(slot),
                        format!("Unclassified identifier 0x{:02X}", 0x2f + slot))?;
                }
            }
        }
        Ok(())
    })();

    compare_pressure_records(&mut trace);
    trace.outcome = match result {
        Ok(()) if trace.module_verified => "TPMS module identified and matched to its profile. Supported reads completed.".into(),
        Ok(()) => "Module identification completed, but no supported module profile matched.".into(),
        Err(error) if trace.module_verified => format!("Module verified; a profile-supported read stopped: {error:?}."),
        Err(error) => format!("Module discovery stopped: {error:?}. No profile-specific TPMS reads were issued."),
    };
    if trace.entries.last().is_some_and(|entry| entry.complete) {
        match restore_dashboard(&mut trace, &mut exchange, automatic) {
            Ok(()) => trace.outcome.push_str(" Normal OBD-II communication restored."),
            Err(error) => {
                trace.reconnect_required = true;
                trace.outcome.push_str(&format!(" Restoration failed: {error:?}; reconnect required."));
            }
        }
    } else {
        trace.reconnect_required = true;
        trace.outcome.push_str(" Serial stream unsynchronized; reconnect required.");
    }
    trace
}

pub(crate) fn scan_port(port: &mut dyn SerialPort, vehicle_target: TpmsTarget, research_identifiers: bool) -> Result<ProbeTrace, TransportError> {
    let timeout = port.timeout();
    port.set_timeout(SERIAL_TIMEOUT).map_err(super::io_error)?;
    let mut trace = run_profile_scan(vehicle_target, research_identifiers, |command, response| {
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

    #[test]
    fn profile_scan_identifies_module_before_requesting_pressure_data() {
        let mut commands = Vec::new();
        let trace = run_profile_scan(TpmsTarget::JeepCompass2014Wcm, false, |cmd, raw| {
            commands.push(cmd.to_owned());
            let reply = match cmd {
                "ATDPN" => "6\r",
                IDENTIFICATION_REQUEST => CAPTURED_IDENT,
                PRESSURE_REQUEST => "500 06 61 3B 21 22 22 21 00\r",
                "0100" => "7E8 06 41 00 BE 3F A8 13\r",
                _ if cmd.starts_with("0221") || cmd.starts_with("0418") => "NO DATA\r",
                _ => "OK\r",
            };
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        let identification_index = commands.iter().position(|cmd| cmd == IDENTIFICATION_REQUEST).unwrap();
        let pressure_index = commands.iter().position(|cmd| cmd == PRESSURE_REQUEST).unwrap();
        assert!(identification_index < pressure_index, "module identity must precede profile reads");
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
        assert!(!trace.reconnect_required, "{}", trace.outcome);
    }

    #[test]
    fn profile_scan_does_not_request_pressure_for_an_unknown_module() {
        let mut commands = Vec::new();
        let unknown_ident = CAPTURED_IDENT.replace("41 51", "41 52");
        let trace = run_profile_scan(TpmsTarget::JeepCompass2014Wcm, false, |cmd, raw| {
            commands.push(cmd.to_owned());
            let reply = match cmd {
                "ATDPN" => "6\r",
                IDENTIFICATION_REQUEST => unknown_ident.as_str(),
                "0100" => "7E8 06 41 00 BE 3F A8 13\r",
                _ => "OK\r",
            };
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(commands.iter().any(|cmd| cmd == IDENTIFICATION_REQUEST));
        assert!(!commands.iter().any(|cmd| cmd == PRESSURE_REQUEST));
        assert!(!trace.module_verified);
        assert_eq!(trace.identified_part_number.as_deref(), Some("05026218AR"));
        assert!(!trace.reconnect_required, "{}", trace.outcome);
    }

    #[test]
    fn live_compass_capture_replays_module_first_and_all_ten_profile_reads() {
        let mut commands = Vec::new();
        let trace = run_profile_scan(TpmsTarget::JeepCompass2014Wcm, false, |cmd, raw| {
            commands.push(cmd.to_owned());
            let reply = match cmd {
                "ATDPN" => "6\r",
                IDENTIFICATION_REQUEST => CAPTURED_IDENT,
                PRESSURE_REQUEST => "500 06 61 3B 22 22 23 21 00\r",
                "0221200000000000" => "500 07 61 20 22 4D FF 81 C2\r",
                "0221210000000000" => "500 07 61 21 22 4A FF 81 C2\r",
                "0221220000000000" => "500 07 61 22 23 4E FF 81 C2\r",
                "0221230000000000" => "500 07 61 23 21 59 05 03 C0\r",
                "0221240000000000" => "500 07 61 24 00 00 00 00 00\r",
                "0221250000000000" => "500 04 61 25 00 00 00 00 00\r",
                "0221260000000000" => "500 04 61 26 00 00 00 00 00\r",
                "0221270000000000" => "500 04 61 27 00 00 00 00 00\r",
                "0221280000000000" => "500 04 61 28 40 00 00 00 00\r",
                "041800FF00000000" => "500 10 08 58 02 55 03 20 55\r500 21 04 E0 0E 32 05 01 30\r",
                "0100" => "7E8 06 41 00 BE 3E B8 13\r7E9 06 41 00 98 18 00 01\r",
                _ => "OK\r",
            };
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        let identification_index = commands.iter().position(|cmd| cmd == IDENTIFICATION_REQUEST).unwrap();
        let pressure_index = commands.iter().position(|cmd| cmd == PRESSURE_REQUEST).unwrap();
        assert!(identification_index < pressure_index);
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert!(trace.module_verified);
        assert_eq!(trace.candidate_pressures_psi, Some([34, 34, 35, 33]));
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        assert_eq!(trace.additional_reads.len(), 10);
        assert_eq!(trace.additional_reads.iter().filter(|read| read.observation.is_some()).count(), 10);
        assert!(!trace.reconnect_required, "{}", trace.outcome);

        // The five individual records are separate from the four diagnostic
        // records. Preserve raw replies and keep every interpretation marked
        // unverified, including the additional fifth module slot.
        let expected_sensors = [
            (0x20, 34, 27, 0x81),
            (0x21, 34, 24, 0x81),
            (0x22, 35, 28, 0x81),
            (0x23, 33, 39, 0x03),
        ];
        for (index, &(identifier, pressure, temperature, status)) in expected_sensors.iter().enumerate() {
            let observation = trace.additional_reads[index].observation.as_ref().unwrap();
            assert!(!observation.verified);
            assert_eq!(observation.raw_pdu, vec![0x61, identifier, pressure, [0x4d, 0x4a, 0x4e, 0x59][index], [0xff, 0xff, 0xff, 0x05][index], status, [0xc2, 0xc2, 0xc2, 0xc0][index]]);
            let ReadResult::Sensors(sensors) = &observation.result else { panic!("expected sensor record") };
            assert_eq!(sensors.len(), 1);
            assert_eq!(sensors[0].slot, index as u8 + 1);
            assert_eq!(sensors[0].raw_pressure, Some(pressure));
            assert_eq!(sensors[0].candidate_temperature_c, Some(temperature));
            assert_eq!(sensors[0].raw_status, Some(status));
            assert_eq!(sensors[0].sensor_id, None);
        }

        let fifth = trace.additional_reads[4].observation.as_ref().unwrap();
        assert!(!fifth.verified);
        assert_eq!(fifth.raw_pdu, vec![0x61, 0x24, 0, 0, 0, 0, 0]);
        let ReadResult::Sensors(fifth_sensor) = &fifth.result else { panic!("expected fifth raw sensor record") };
        assert_eq!(fifth_sensor.len(), 1);
        assert_eq!(fifth_sensor[0].slot, 5);
        assert_eq!(fifth_sensor[0].raw_pressure, Some(0));
        assert_eq!(fifth_sensor[0].sensor_id, None);

        for index in 0..4 {
            let diagnostic = trace.additional_reads[5 + index].observation.as_ref().unwrap();
            assert!(!diagnostic.verified);
            assert_eq!(diagnostic.raw_pdu, vec![0x61, 0x25 + index as u8, if index == 3 { 0x40 } else { 0 }, 0]);
        }

        let dtc = trace.additional_reads[9].observation.as_ref().unwrap();
        assert!(!dtc.verified);
        assert_eq!(dtc.raw_pdu, vec![0x58, 2, 0x55, 3, 0x20, 0x55, 4, 0xe0]);
        let ReadResult::Faults(codes) = &dtc.result else { panic!("expected decoded fault records") };
        assert_eq!(codes.iter().map(|code| (code.code.as_str(), code.raw_status)).collect::<Vec<_>>(),
            [("C1503", 0x20), ("C1504", 0xe0)]);
    }

    #[test]
    fn identification_part_number_is_parsed_before_catalog_resolution() {
        let known = IdentificationObservation {
            declared_pdu_length: 22,
            captured_pdu_hex: "5A 87 03 64 82 56 FF 36 0E 32 05 01 30 35 30 32 36 32 31 38 41 51".into(),
            complete: true,
            frame_count: 4,
        };
        assert_eq!(identification_part_number(&known).as_deref(), Some("05026218AQ"));
        assert_eq!(
            crate::service::tpms::catalog::identify_by_part_number("05026218AQ"),
            Some(Profile::Vehicle(TpmsTarget::JeepCompass2014Wcm))
        );

        let mut unknown = known.clone();
        unknown.captured_pdu_hex = unknown.captured_pdu_hex.replace("41 51", "41 52");
        assert_eq!(identification_part_number(&unknown).as_deref(), Some("05026218AR"));
        assert_eq!(crate::service::tpms::catalog::identify_by_part_number("05026218AR"), None);

        unknown.complete = false;
        assert_eq!(identification_part_number(&unknown), None);
    }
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
        let trace = run_live_scan(false, |cmd, raw| {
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
        let trace = run_live_scan(false, |cmd, raw| {
            raw.extend_from_slice(if cmd == PRESSURE_REQUEST { b"NO DATA\r" } else { response(cmd).as_bytes() });
            Ok(())
        });
        assert!(trace.candidate_pressures_psi.is_none());
        assert!(trace.identification.is_some());
        assert!(!trace.reconnect_required);
    }
    #[test]
    fn timeout_stops_without_more_traffic() {
        let trace = run_live_scan(false, |cmd, raw| {
            if cmd == PRESSURE_REQUEST { return Err(TransportError::Timeout); }
            raw.extend_from_slice(response(cmd).as_bytes()); Ok(())
        });
        assert!(trace.reconnect_required);
        assert_eq!(trace.entries.last().unwrap().command, PRESSURE_REQUEST);
    }
    #[test]
    fn restoration_requires_ecu_reply() {
        let trace = run_live_scan(false, |cmd, raw| {
            raw.extend_from_slice(if cmd == "0100" { b"NO DATA\r" } else { response(cmd).as_bytes() }); Ok(())
        });
        assert!(trace.reconnect_required);
        assert!(trace.candidate_pressures_psi.is_some());
    }
    const CAPTURED_IDENT: &str = "500 10 16 5A 87 03 64 82 56\r500 21 FF 36 0E 32 05 01 30\r500 22 35 30 32 36 32 31 38\r500 23 41 51 00 00 00 00 00\r";

    // Complete diagnostic and adapter command sequence from the supplied
    // Compass capture. ISO-TP padding is deliberately retained in responses.
    const LIVE_CAPTURE: &[(&str, &str)] = &[
        ("ATDPN", "6\r"), ("ATDPN", "6\r"),
        ("ATE0", "OK\r"), ("ATL0", "OK\r"), ("ATH1", "OK\r"),
        ("ATS1", "OK\r"), ("ATD0", "OK\r"), ("ATCEA", "OK\r"),
        ("ATR1", "OK\r"), ("ATCAF0", "OK\r"), ("ATCFC0", "OK\r"),
        ("ATAT0", "OK\r"), ("ATST64", "OK\r"), ("ATSH600", "OK\r"),
        ("ATCRA500", "OK\r"),
        (PRESSURE_REQUEST, "500 06 61 3B 22 22 23 21 00\r"),
        ("ATAL", "OK\r"), ("ATFCSH600", "OK\r"), ("ATFCSD300005", "OK\r"),
        ("ATFCSM1", "OK\r"), ("ATCFC1", "OK\r"),
        (IDENTIFICATION_REQUEST, CAPTURED_IDENT),
        ("0221200000000000", "500 07 61 20 22 4B FF 81 C2\r"),
        ("0221250000000000", "500 04 61 25 00 00 FF 81 C2\r"),
        ("0221210000000000", "500 07 61 21 22 48 FF 81 C2\r"),
        ("0221260000000000", "500 04 61 26 00 00 FF 81 C2\r"),
        ("0221220000000000", "500 07 61 22 23 4C 7F C3 C3\r"),
        ("0221270000000000", "500 04 61 27 00 00 7F C3 C3\r"),
        ("0221230000000000", "500 07 61 23 21 59 05 03 C0\r"),
        ("0221280000000000", "500 04 61 28 40 00 05 03 C0\r"),
        ("041800FF00000000", "500 05 58 01 55 04 E0 03 C0\r"),
        ("ATD", "OK\r"), ("ATTP6", "OK\r"), ("ATE0", "OK\r"),
        ("ATL0", "OK\r"), ("ATH1", "OK\r"), ("ATS1", "OK\r"),
        ("ATD0", "OK\r"), ("ATCEA", "OK\r"), ("ATR1", "OK\r"),
        ("ATCAF1", "OK\r"), ("ATCFC1", "OK\r"), ("ATFCSM0", "OK\r"),
        ("ATSH7DF", "OK\r"), ("ATCRA", "OK\r"), ("ATAT1", "OK\r"),
        ("ATNL", "OK\r"),
        ("0100", "7E8 06 41 00 BE 3E B8 13\r7E9 06 41 00 98 18 00 01\r"),
        ("ATDPN", "6\r"),
    ];

    fn replay_live_capture(mismatch: bool) -> ProbeTrace {
        let mut replies = LIVE_CAPTURE.iter();
        let trace = run_live_scan(false, |cmd, raw| {
            let &(expected, reply) = replies.next().expect("unexpected extra command");
            assert_eq!(cmd, expected);
            let reply = if mismatch && cmd == "0221200000000000" {
                "500 07 61 20 23 4B FF 81 C2\r"
            } else { reply };
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(replies.next().is_none(), "capture ended early");
        trace
    }

    #[test]
    fn compass_vehicle_capture_decodes_all_nine_reads() {
        let trace = replay_live_capture(false);
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.identified_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.module_name.as_deref(), Some("Wireless Control Module (WCM)"));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
        assert_eq!(trace.candidate_pressures_psi, Some([34, 34, 35, 33]));
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        assert_eq!(trace.additional_reads.len(), 9);
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        let expected = [
            (34, 25, 0x81, 0, 0xff, 0xc2),
            (34, 22, 0x81, 0, 0xff, 0xc2),
            (35, 26, 0xc3, 0, 0x7f, 0xc3),
            (33, 39, 0x03, 0x40, 0x05, 0xc0),
        ];
        for (i, &(pressure, temp, status, fault, unknown_a, unknown_b)) in expected.iter().enumerate() {
            let observation = trace.additional_reads[2 * i].observation.as_ref().unwrap();
            assert!(!observation.verified);
            assert_eq!(observation.raw_pdu.len(), 7);
            assert_eq!(observation.raw_pdu[4], unknown_a);
            assert_eq!(observation.raw_pdu[6], unknown_b);
            let ReadResult::Sensors(sensors) = &observation.result else { panic!("expected sensors") };
            let sensor = &sensors[0];
            assert_eq!(sensor.slot, i as u8 + 1);
            assert_eq!(sensor.raw_pressure, Some(pressure));
            assert_eq!(sensor.pressure_kpa, Some(f64::from(pressure) * 6.894757293168));
            assert_eq!(sensor.candidate_temperature_c, Some(temp));
            assert_eq!(sensor.raw_status, Some(status));
            assert_eq!(sensor.sensor_id, None);
            let diag = trace.additional_reads[2 * i + 1].observation.as_ref().unwrap();
            assert!(!diag.verified);
            assert_eq!(diag.raw_pdu, vec![0x61, 0x25 + i as u8, fault, 0]);
            let ReadResult::Sensors(sensors) = &diag.result else { panic!("expected diagnostics") };
            assert_eq!(sensors[0].raw_fault_bits, Some(fault));
            assert_eq!(sensors[0].raw_warning_bits, Some(0));
        }
        let faults = trace.additional_reads[8].observation.as_ref().unwrap();
        assert!(!faults.verified);
        assert_eq!(faults.raw_pdu, vec![0x58, 1, 0x55, 4, 0xe0]);
        let ReadResult::Faults(records) = &faults.result else { panic!("expected faults") };
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].code, "C1504");
        assert_eq!(records[0].raw_status, 0xe0);
    }

    #[test]
    fn compass_second_vehicle_capture_replays_exact_live_values() {
        // Second real capture from the same matched 05026218AQ WCM.
        // Keep the raw response bytes exact; semantic field meanings remain
        // experimental and every decoded observation must remain unverified.
        let mut expected = LIVE_CAPTURE.to_vec();
        for (command, reply) in &mut expected {
            *reply = match *command {
                PRESSURE_REQUEST => "500 06 61 3B 21 22 22 21 00\r",
                "0221200000000000" => "500 07 61 20 21 46 FF A1 C2\r",
                "0221250000000000" => "500 04 61 25 00 00 00 00 00\r",
                "0221210000000000" => "500 07 61 21 22 4A FF 81 C2\r",
                "0221260000000000" => "500 04 61 26 00 00 00 00 00\r",
                "0221220000000000" => "500 07 61 22 22 47 FF A1 C2\r",
                "0221270000000000" => "500 04 61 27 00 00 00 00 00\r",
                "0221230000000000" => "500 07 61 23 21 59 05 03 C0\r",
                "0221280000000000" => "500 04 61 28 40 00 00 00 00\r",
                "041800FF00000000" => "500 10 08 58 02 55 03 20 55\r500 21 04 E0 0E 32 05 01 30\r",
                _ => *reply,
            };
        }
        // Match the real scan order: identify the module before the
        // aggregate pressure request.
        let pressure_index = expected.iter().position(|(command, _)| *command == PRESSURE_REQUEST).unwrap();
        let pressure = expected.remove(pressure_index);
        let identification_index = expected.iter().position(|(command, _)| *command == IDENTIFICATION_REQUEST).unwrap();
        expected.insert(identification_index + 1, pressure);
        let mut replies = expected.into_iter();
        let trace = run_live_scan(false, |cmd, raw| {
            let (command, reply) = replies.next().expect("unexpected extra command");
            assert_eq!(cmd, command);
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(replies.next().is_none(), "capture ended early");
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.identified_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
        assert_eq!(trace.candidate_pressures_psi, Some([33, 34, 34, 33]));
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        let aggregate = trace.observation.as_ref().unwrap();
        assert!(!aggregate.verified);
        assert_eq!(aggregate.raw_pdu, vec![0x61, 0x3b, 33, 34, 34, 33]);
        assert_eq!(trace.additional_reads.len(), 9);
        let expected_sensors = [
            (33, 20, 0xa1, 0),
            (34, 24, 0x81, 0),
            (34, 21, 0xa1, 0),
            (33, 39, 0x03, 0x40),
        ];
        for (i, (pressure, temperature, status, fault)) in expected_sensors.into_iter().enumerate() {
            let observation = trace.additional_reads[i * 2].observation.as_ref().unwrap();
            assert!(!observation.verified);
            let ReadResult::Sensors(sensors) = &observation.result else { panic!("expected sensor record") };
            assert_eq!(sensors.len(), 1);
            assert_eq!(sensors[0].slot, i as u8 + 1);
            assert_eq!(sensors[0].raw_pressure, Some(pressure));
            assert_eq!(sensors[0].candidate_temperature_c, Some(temperature));
            assert_eq!(sensors[0].raw_status, Some(status));
            assert_eq!(sensors[0].sensor_id, None);
            let diagnostic = trace.additional_reads[i * 2 + 1].observation.as_ref().unwrap();
            assert!(!diagnostic.verified);
            assert_eq!(diagnostic.raw_pdu, vec![0x61, 0x25 + i as u8, fault, 0]);
        }
        let dtcs = trace.additional_reads[8].observation.as_ref().unwrap();
        assert!(!dtcs.verified);
        assert_eq!(dtcs.raw_pdu, vec![0x58, 2, 0x55, 3, 0x20, 0x55, 4, 0xe0]);
        let ReadResult::Faults(records) = &dtcs.result else { panic!("expected fault records") };
        assert_eq!(records.iter().map(|f| (f.code.as_str(), f.raw_status)).collect::<Vec<_>>(),
            vec![("C1503", 0x20), ("C1504", 0xe0)]);
    }

    #[test]
    fn changed_pressure_byte_is_reported_without_replacing_aggregate() {
        let trace = replay_live_capture(true);
        assert_eq!(trace.pressure_agreement, [Some(false), Some(true), Some(true), Some(true)]);
        assert_eq!(trace.candidate_pressures_psi, Some([34, 34, 35, 33]));
        let observation = trace.additional_reads[0].observation.as_ref().unwrap();
        let ReadResult::Sensors(sensors) = &observation.result else { panic!("expected sensors") };
        assert_eq!(sensors[0].raw_pressure, Some(35));
        assert_eq!(sensors[0].pressure_kpa, None);
        assert!(!trace.reconnect_required);
    }

    #[test]
    fn research_reads_are_opt_in_raw_and_restore_dashboard() {
        let mut expected = LIVE_CAPTURE.to_vec();
        let restore = expected.iter().position(|(command, _)| *command == "ATD").unwrap();
        expected[15].1 = "500 06 61 3B 22 22 23 21 C0\r";
        expected.splice(restore..restore, [
            ("0221300000000000", "500 06 61 30 E0 01 49 35 C0\r"),
            ("0221310000000000", "500 03 7F 21 31 00 00 00 00\r"),
            ("0221320000000000", "NO DATA\r"),
            ("0221330000000000", "500 06 61 33 E0 01 46 79 C0\r"),
        ]);
        let mut replies = expected.into_iter();
        let trace = run_live_scan(true, |cmd, raw| {
            let (command, reply) = replies.next().expect("unexpected extra command");
            assert_eq!(cmd, command);
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(replies.next().is_none());
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        assert_eq!(trace.additional_reads.len(), 13);
        let observation = trace.additional_reads[9].observation.as_ref().unwrap();
        assert_eq!(observation.result, ReadResult::Raw(vec![0xe0, 1, 0x49, 0x35]));
        assert!(!observation.verified);
        assert!(trace.additional_reads[10].observation.is_none());
        assert!(trace.additional_reads[11].observation.is_none());
        assert!(trace.additional_reads[12].observation.is_some());
    }

    #[test]
    fn compass_research_capture_replays_all_thirteen_reads_with_anonymized_ids() {
        // Vehicle-tested sequence and response lengths; identifier payloads
        // deliberately replaced with synthetic values. Do not publish the
        // owner's actual identifier bytes or infer their meaning.
        let mut expected = LIVE_CAPTURE.to_vec();
        let pressure = expected.iter_mut().find(|(command, _)| *command == PRESSURE_REQUEST).unwrap();
        pressure.1 = "500 06 61 3B 22 22 23 21 C0\r";
        let restore = expected.iter().position(|(command, _)| *command == "ATD").unwrap();
        expected.splice(restore..restore, [
            ("0221300000000000", "500 06 61 30 A1 23 45 67 C0\r"),
            ("0221310000000000", "500 06 61 31 B2 34 56 78 C0\r"),
            ("0221320000000000", "500 06 61 32 F3 45 67 89 C0\r"),
            ("0221330000000000", "500 06 61 33 01 02 03 04 C0\r"),
        ]);
        let mut replies = expected.into_iter();
        let trace = run_live_scan(true, |cmd, raw| {
            let (command, reply) = replies.next().expect("unexpected extra command");
            assert_eq!(cmd, command);
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(replies.next().is_none(), "capture ended early");
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.identified_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.module_name.as_deref(), Some("Wireless Control Module (WCM)"));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
        assert_eq!(trace.candidate_pressures_psi, Some([34, 34, 35, 33]));
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        assert_eq!(trace.additional_reads.len(), 13);
        assert!(trace.additional_reads.iter().all(|read| read.error.is_none() && read.observation.is_some()));
        let expected_raw = [
            [0xa1, 0x23, 0x45, 0x67], [0xb2, 0x34, 0x56, 0x78],
            [0xf3, 0x45, 0x67, 0x89], [0x01, 0x02, 0x03, 0x04],
        ];
        for (i, bytes) in expected_raw.iter().enumerate() {
            let observation = trace.additional_reads[9 + i].observation.as_ref().unwrap();
            assert_eq!(observation.result, ReadResult::Raw(bytes.to_vec()));
            assert_eq!(&observation.raw_pdu[..2], &[0x61, 0x30 + i as u8]);
            assert_eq!(&observation.raw_pdu[2..], bytes.as_slice());
            assert!(!observation.verified);
        }
        for observation in trace.observation.iter().chain(trace.additional_reads.iter().filter_map(|r| r.observation.as_ref())) {
            if let ReadResult::Sensors(sensors) = &observation.result {
                assert!(sensors.iter().all(|sensor| sensor.sensor_id.is_none()));
            }
            assert!(!observation.verified);
        }
    }

    #[test]
    fn compass_changed_measurements_decode_without_inferring_freshness() {
        let before = replay_live_capture(false);
        let mut expected = LIVE_CAPTURE.to_vec();
        // The latest supplied capture changed these five responses. The
        // other normal diagnostic records and restoration were unchanged.
        for (command, reply) in &mut expected {
            *reply = match *command {
                PRESSURE_REQUEST => "500 06 61 3B 22 21 22 21 C0\r",
                "0221210000000000" => "500 07 61 21 21 42 FF A1 C2\r",
                "0221260000000000" => "500 04 61 26 00 00 FF A1 C2\r",
                "0221220000000000" => "500 07 61 22 22 43 FF A1 C2\r",
                "0221270000000000" => "500 04 61 27 00 00 FF A1 C2\r",
                _ => *reply,
            };
        }
        // Optional identifier values replaced with synthetic values.
        let restore = expected.iter().position(|(command, _)| *command == "ATD").unwrap();
        expected.splice(restore..restore, [
            ("0221300000000000", "500 06 61 30 A1 23 45 67 C0\r"),
            ("0221310000000000", "500 06 61 31 B2 34 56 78 C0\r"),
            ("0221320000000000", "500 06 61 32 F3 45 67 89 C0\r"),
            ("0221330000000000", "500 06 61 33 01 02 03 04 C0\r"),
        ]);
        let mut replies = expected.into_iter();
        let trace = run_live_scan(true, |cmd, raw| {
            let (command, reply) = replies.next().expect("unexpected extra command");
            assert_eq!(cmd, command);
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(replies.next().is_none(), "capture ended early");
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.identified_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.module_name.as_deref(), Some("Wireless Control Module (WCM)"));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
        assert_eq!(trace.candidate_pressures_psi, Some([34, 33, 34, 33]));
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        assert_eq!(trace.additional_reads.len(), 13);
        assert!(trace.additional_reads.iter().all(|r| r.error.is_none() && r.observation.is_some()));
        for (i, (pressure, temperature, status, fault, changed)) in [
            (34, 25, 0x81, 0, false),
            (33, 16, 0xa1, 0, true),
            (34, 17, 0xa1, 0, true),
            (33, 39, 0x03, 0x40, false),
        ].into_iter().enumerate() {
            let previous = before.additional_reads[i * 2].observation.as_ref().unwrap();
            let observation = trace.additional_reads[i * 2].observation.as_ref().unwrap();
            assert_eq!(observation.raw_pdu != previous.raw_pdu, changed);
            assert!(!observation.verified);
            let ReadResult::Sensors(sensors) = &observation.result else { panic!("expected sensor record") };
            let sensor = &sensors[0];
            assert_eq!(sensor.slot, i as u8 + 1);
            assert_eq!(sensor.raw_pressure, Some(pressure));
            assert_eq!(sensor.pressure_kpa, Some(f64::from(pressure) * 6.894757293168));
            assert_eq!(sensor.candidate_temperature_c, Some(temperature));
            assert_eq!(sensor.raw_status, Some(status));
            assert_eq!(sensor.sensor_id, None);
            let diagnostic = trace.additional_reads[i * 2 + 1].observation.as_ref().unwrap();
            assert_eq!(diagnostic.raw_pdu, vec![0x61, 0x25 + i as u8, fault, 0]);
            assert_eq!(diagnostic.raw_pdu, before.additional_reads[i * 2 + 1].observation.as_ref().unwrap().raw_pdu);
        }
        let faults = trace.additional_reads[8].observation.as_ref().unwrap();
        assert_eq!(faults.raw_pdu, vec![0x58, 1, 0x55, 4, 0xe0]);
        assert_eq!(faults.raw_pdu, before.additional_reads[8].observation.as_ref().unwrap().raw_pdu);
        assert!(trace.additional_reads.iter().all(|r| !r.observation.as_ref().unwrap().verified));
    }

    #[test]
    fn compass_two_fault_capture_reassembles_multiframe_dtc_response() {
        let mut expected = LIVE_CAPTURE.to_vec();
        for (command, reply) in &mut expected {
            *reply = match *command {
                PRESSURE_REQUEST => "500 06 61 3B 22 22 24 21 C0\r",
                "0221200000000000" => "500 07 61 20 22 51 FF A1 C2\r",
                "0221250000000000" => "500 04 61 25 00 00 FF A1 C2\r",
                "0221210000000000" => "500 07 61 21 22 4B FF A1 C2\r",
                "0221260000000000" => "500 04 61 26 00 00 FF A1 C2\r",
                "0221220000000000" => "500 07 61 22 24 55 FF 81 C2\r",
                "0221270000000000" => "500 04 61 27 00 00 FF 81 C2\r",
                "041800FF00000000" => "500 10 08 58 02 55 03 20 55\r500 21 04 E0 0E 32 05 01 30\r",
                _ => *reply,
            };
        }
        // Preserve response shape and padding; replace private identifier bytes.
        let restore = expected.iter().position(|(command, _)| *command == "ATD").unwrap();
        expected.splice(restore..restore, [
            ("0221300000000000", "500 06 61 30 A1 23 45 67 30\r"),
            ("0221310000000000", "500 06 61 31 B2 34 56 78 30\r"),
            ("0221320000000000", "500 06 61 32 F3 45 67 89 30\r"),
            ("0221330000000000", "500 06 61 33 01 02 03 04 30\r"),
        ]);
        let mut replies = expected.into_iter();
        let trace = run_live_scan(true, |cmd, raw| {
            let (command, reply) = replies.next().expect("unexpected extra command");
            assert_eq!(cmd, command);
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert!(replies.next().is_none());
        assert!(!trace.reconnect_required, "{}", trace.outcome);
        assert_eq!(trace.module_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.identified_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.module_name.as_deref(), Some("Wireless Control Module (WCM)"));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
        assert_eq!(trace.candidate_pressures_psi, Some([34, 34, 36, 33]));
        assert_eq!(trace.pressure_agreement, [Some(true); 4]);
        assert_eq!(trace.additional_reads.len(), 13);
        assert!(trace.additional_reads.iter().all(|r| r.error.is_none() && r.observation.is_some()));
        let observation = trace.additional_reads[8].observation.as_ref().unwrap();
        assert!(!observation.verified);
        assert_eq!(observation.raw_pdu, vec![0x58, 2, 0x55, 3, 0x20, 0x55, 4, 0xe0]);
        let ReadResult::Faults(faults) = &observation.result else { panic!("expected fault records") };
        assert_eq!(faults.len(), 2);
        assert_eq!((faults[0].code.as_str(), faults[0].raw_status), ("C1503", 0x20));
        assert_eq!((faults[1].code.as_str(), faults[1].raw_status), ("C1504", 0xe0));
        for (i, (pressure, temperature, status, fault)) in [
            (34, 31, 0xa1, 0), (34, 25, 0xa1, 0),
            (36, 35, 0x81, 0), (33, 39, 0x03, 0x40),
        ].into_iter().enumerate() {
            let observation = trace.additional_reads[i * 2].observation.as_ref().unwrap();
            let ReadResult::Sensors(sensors) = &observation.result else { panic!("expected sensors") };
            assert_eq!(sensors[0].raw_pressure, Some(pressure));
            assert_eq!(sensors[0].candidate_temperature_c, Some(temperature));
            assert_eq!(sensors[0].raw_status, Some(status));
            assert_eq!(sensors[0].sensor_id, None);
            let diagnostic = trace.additional_reads[i * 2 + 1].observation.as_ref().unwrap();
            assert_eq!(diagnostic.raw_pdu, vec![0x61, 0x25 + i as u8, fault, 0]);
        }
        assert_eq!(trace.additional_reads[12].observation.as_ref().unwrap().raw_pdu,
            vec![0x61, 0x33, 1, 2, 3, 4]);
    }

    #[test]
    fn research_security_denial_stops_without_unlock_or_retry() {
        let trace = run_live_scan(true, |cmd, raw| {
            let reply = if cmd == "0221300000000000" {
                "500 03 7F 21 33 00 00 00 00\r"
            } else {
                LIVE_CAPTURE.iter().find(|(command, _)| *command == cmd)
                    .map(|(_, reply)| *reply).expect("unexpected request")
            };
            raw.extend_from_slice(reply.as_bytes());
            Ok(())
        });
        assert_eq!(trace.additional_reads.len(), 10);
        assert!(trace.additional_reads[9].observation.is_none());
        assert!(!trace.entries.iter().any(|e| e.command == "0221310000000000"));
        assert!(!trace.reconnect_required);
    }

    #[test]
    fn captured_module_enables_only_allowlisted_additional_reads() {
        let trace = run_live_scan(false, |cmd, raw| {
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
        assert_eq!(trace.identified_part_number.as_deref(), Some(CAPTURED_PART));
        assert_eq!(trace.module_name.as_deref(), Some("Wireless Control Module (WCM)"));
        assert_eq!(trace.profile_key.as_deref(), Some("jeep-compass-2014-wcm"));
        assert!(trace.module_verified);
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
            let trace = run_live_scan(true, |cmd, raw| {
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
        let trace = run_live_scan(false, |cmd, raw| {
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
        let trace = run_live_scan(false, |cmd, raw| {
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
