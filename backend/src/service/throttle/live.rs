//! Read-only SAE J1979 observations from the conventional 11-bit engine responder.
//! No manufacturer-specific routine, session transition, reset or security access.
use serde::Serialize;
use super::prerequisites::{assess, Prerequisite};

const ENGINE_RESPONSE: u16 = 0x7e8;
const PIDS: &[(u8, &str, &str)] = &[
    (0x05, "Engine coolant temperature", "C"),
    (0x0c, "Engine speed", "rpm"),
    (0x0d, "Vehicle speed", "km/h"),
    (0x11, "Absolute throttle position A", "%"),
    (0x42, "Control module voltage", "V"),
    (0x45, "Relative throttle position", "%"),
    (0x47, "Absolute throttle position B", "%"),
    (0x48, "Absolute throttle position C", "%"),
    (0x49, "Accelerator pedal position D", "%"),
    (0x4a, "Accelerator pedal position E", "%"),
    (0x4b, "Accelerator pedal position F", "%"),
    (0x4c, "Commanded throttle actuator", "%"),
    (0x5a, "Relative accelerator pedal position", "%"),
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub pid: String,
    pub name: &'static str,
    pub unit: &'static str,
    pub supported: Option<bool>,
    pub value: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub responder: &'static str,
    pub readings: Vec<Reading>,
    pub relearn_enabled: bool,
    pub trace: Vec<TraceEntry>,
    pub prerequisites: Vec<Prerequisite>,
}

/// Completed prompt-delimited adapter replies, before decoding. These are
/// adapter text, not a passive CAN bus capture.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceEntry {
    pub command: String,
    pub response: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ScanError {
    Transport(String),
    UnexpectedReply,
    EngineResponderMissing,
}

fn data_len(pid: u8) -> usize {
    match pid {
        0x00 | 0x20 | 0x40 => 4,
        0x0c | 0x42 => 2,
        _ => 1,
    }
}

/// Parse only spaced, header-on, normal ISO-TP single-frame Mode 01 replies.
/// Other emissions responders are never used as substitutes for the engine.
fn parse_reply(pid: u8, reply: &str) -> Result<Option<Vec<u8>>, ScanError> {
    let mut engine = None;
    let mut no_data = false;
    let mut saw_frame = false;
    let command = format!("01{pid:02X}");
    for line in reply.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty()) {
        if line.eq_ignore_ascii_case(&command) || line == "SEARCHING..." {
            continue;
        }
        if line == "NO DATA" {
            if no_data || saw_frame { return Err(ScanError::UnexpectedReply); }
            no_data = true;
            continue;
        }
        if no_data { return Err(ScanError::UnexpectedReply); }
        let mut fields = line.split_ascii_whitespace();
        let header = fields.next().ok_or(ScanError::UnexpectedReply)?;
        if header.len() != 3 || !header.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(ScanError::UnexpectedReply);
        }
        let id = u16::from_str_radix(header, 16).map_err(|_| ScanError::UnexpectedReply)?;
        if !(0x7e8..=0x7ef).contains(&id) { return Err(ScanError::UnexpectedReply); }
        let bytes: Vec<u8> = fields.map(|s| {
            if s.len() != 2 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(ScanError::UnexpectedReply);
            }
            u8::from_str_radix(s, 16).map_err(|_| ScanError::UnexpectedReply)
        }).collect::<Result<_, _>>()?;
        let len = data_len(pid) + 2;
        if bytes.len() < len + 1 || bytes.len() > 8 || bytes[0] as usize != len
            || bytes[1] != 0x41 || bytes[2] != pid {
            return Err(ScanError::UnexpectedReply);
        }
        saw_frame = true;
        if id == ENGINE_RESPONSE {
            if engine.is_some() { return Err(ScanError::UnexpectedReply); }
            engine = Some(bytes[3..len + 1].to_vec());
        }
    }
    if !no_data && !saw_frame { return Err(ScanError::UnexpectedReply); }
    Ok(engine)
}

fn supported(bitmap: Option<u32>, base: u8, pid: u8) -> Option<bool> {
    let offset = pid.checked_sub(base)?;
    if !(1..=32).contains(&offset) { return None; }
    bitmap.map(|bits| bits & (1u32 << (32 - offset)) != 0)
}

fn decode(pid: u8, data: &[u8]) -> Option<f64> {
    if data.len() != data_len(pid) { return None; }
    let value = match pid {
        0x05 => f64::from(data[0]) - 40.0,
        0x0c => f64::from(u16::from_be_bytes([data[0], data[1]])) / 4.0,
        0x0d => f64::from(data[0]),
        0x42 => f64::from(u16::from_be_bytes([data[0], data[1]])) / 1000.0,
        0x11 | 0x45 | 0x47..=0x4c | 0x5a => f64::from(data[0]) * 100.0 / 255.0,
        _ => return None,
    };
    Some(value)
}

/// The caller supplies only a private exchange implementation; callers cannot
/// choose arbitrary commands. Never query unadvertised PIDs or guess readings.
pub(crate) fn scan(mut exchange: impl FnMut(&str) -> Result<String, ScanError>) -> Result<Snapshot, ScanError> {
    let mut trace = Vec::new();
    let mut query = |pid: u8| {
        let command = format!("01{pid:02X}");
        let response = exchange(&command)?;
        let parsed = parse_reply(pid, &response);
        trace.push(TraceEntry { command, response });
        parsed
    };
    let first = query(0x00)?.ok_or(ScanError::EngineResponderMissing)?;
    let mut bitmap = [Some(u32::from_be_bytes(first.try_into().map_err(|_| ScanError::UnexpectedReply)?)), None, None];
    for index in 1..3 {
        if supported(bitmap[index - 1], ((index - 1) * 32) as u8, (index * 32) as u8) != Some(true) { break; }
        let Some(data) = query((index * 32) as u8)? else { break; };
        bitmap[index] = Some(u32::from_be_bytes(data.try_into().map_err(|_| ScanError::UnexpectedReply)?));
    }
    // A known absent continuation means the subsequent ranges are unsupported.
    for index in 1..3 {
        if bitmap[index].is_none() && bitmap[index - 1].is_some_and(|bits| bits & 1 == 0) {
            bitmap[index] = Some(0);
        }
    }
    let mut readings = Vec::with_capacity(PIDS.len());
    for &(pid, name, unit) in PIDS {
        let group = usize::from((pid - 1) / 32);
        let advertised = supported(bitmap[group], (group * 32) as u8, pid);
        let value = if advertised == Some(true) {
            query(pid)?.and_then(|data| decode(pid, &data))
        } else { None };
        readings.push(Reading { pid: format!("01{pid:02X}"), name, unit, supported: advertised, value });
    }
    let prerequisites = assess(&readings);
    Ok(Snapshot {
        responder: "7E8 (standard 11-bit engine emissions responder)",
        readings, relearn_enabled: false, trace, prerequisites,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_and_real_zero() {
        assert_eq!(decode(0x0c, &[0x0b, 0xb8]), Some(750.0));
        assert_eq!(decode(0x42, &[0x30, 0x0c]), Some(12.3));
        assert_eq!(decode(0x11, &[0xff]), Some(100.0));
        assert_eq!(decode(0x45, &[0]), Some(0.0));
        assert_eq!(decode(0x05, &[0]), Some(-40.0));
        assert_eq!(decode(0x42, &[0]), None);
    }

    #[test]
    fn only_engine_response_and_exact_pid() {
        assert_eq!(parse_reply(0x11, "7E9 03 41 11 FF\r7E8 03 41 11 00"), Ok(Some(vec![0])));
        assert_eq!(parse_reply(0x11, "7E9 03 41 11 FF"), Ok(None));
        assert_eq!(parse_reply(0x11, "NO DATA"), Ok(None));
        for bad in ["", "CAN ERROR", "7E8 03 41 12 00", "7E8 03 41 11", "7E8 03 41 11 ZZ", "7E8 03 41 11 00\n7E8 03 41 11 FF", "NO DATA\n7E8 03 41 11 00"] {
            assert_eq!(parse_reply(0x11, bad), Err(ScanError::UnexpectedReply));
        }
    }

    #[test]
    fn discovery_and_missing_are_not_zero() {
        let mut commands = Vec::new();
        let result = scan(|cmd| {
            commands.push(cmd.to_owned());
            Ok(match cmd {
                "0100" => "7E8 06 41 00 00 10 80 01", // RPM, throttle A, continuation
                "0120" => "7E8 06 41 20 00 00 00 01",
                "0140" => "7E8 06 41 40 40 00 00 00", // voltage only
                "010C" => "7E8 04 41 0C 00 00",
                "0111" => "NO DATA",
                "0142" => "7E8 04 41 42 30 0C",
                _ => panic!("unexpected command: {cmd}"),
            }.to_owned())
        }).unwrap();
        assert_eq!(commands, ["0100", "0120", "0140", "010C", "0111", "0142"]);
        let get = |pid: &str| result.readings.iter().find(|r| r.pid == pid).unwrap();
        assert_eq!(get("010C").value, Some(0.0));
        assert_eq!(get("0111").supported, Some(true));
        assert_eq!(get("0111").value, None);
        assert_eq!(get("0145").supported, Some(false));
        assert!(!result.relearn_enabled);
    }

    #[test]
    fn compass_live_capture_regression() {
        // Actual adapter replies from the 2014 Compass, 2026-12-04 02:22 UTC.
        let report = scan(|cmd| Ok(match cmd {
            "0100" => "7E8 06 41 00 BE 3E B8 13 \r7E9 06 41 00 98 18 00 01 \r\r",
            "0120" => "7E8 06 41 20 80 07 E0 11 \r7E9 06 41 20 80 01 80 01 \r\r",
            "0140" => "7E8 06 41 40 FE D0 80 00 \r7E9 06 41 40 40 80 00 00 \r\r",
            "0105" => "7E8 03 41 05 5E \r7E9 03 41 05 5E \r\r",
            "010C" => "7E8 04 41 0C 00 00 \r7E9 04 41 0C 00 00 \r\r",
            "010D" => "7E8 03 41 0D 00 \r7E9 03 41 0D 00 \r\r",
            "0111" => "7E8 03 41 11 2F \r\r",
            "0142" => "7E8 04 41 42 31 19 \r7E9 04 41 42 30 84 \r\r",
            "0145" => "7E8 03 41 45 15 \r\r",
            "0147" => "7E8 03 41 47 2F \r\r",
            "0149" => "7E8 03 41 49 2D \r7E9 03 41 49 2D \r\r",
            "014A" => "7E8 03 41 4A 16 \r\r",
            "014C" => "7E8 03 41 4C 15 \r\r",
            _ => panic!("Unexpected command: {cmd}"),
        }.to_owned())).unwrap();
        assert_eq!(report.trace.len(), 13);
        assert_eq!(report.readings.iter().filter(|r| r.value.is_some()).count(), 10);
        assert_eq!(report.readings.iter().filter(|r| r.supported == Some(false)).count(), 3);
        let voltage = report.readings.iter().find(|r| r.pid == "0142").unwrap();
        assert_eq!(voltage.value, Some(12.569));
        assert_eq!(report.trace[0].command, "0100");
        assert_eq!(report.trace[0].response, "7E8 06 41 00 BE 3E B8 13 \r7E9 06 41 00 98 18 00 01 \r\r");
        assert!(!report.relearn_enabled);
    }

    #[test]
    fn missing_continuation_is_unknown_and_no_engine_stops() {
        let report = scan(|cmd| Ok(match cmd {
            "0100" => "7E8 06 41 00 00 00 00 01",
            "0120" => "NO DATA",
            _ => panic!("unexpected command"),
        }.to_owned())).unwrap();
        assert_eq!(report.readings.iter().find(|r| r.pid == "0142").unwrap().supported, None);
        assert!(matches!(scan(|_| Ok("7E9 06 41 00 FF FF FF FF".into())), Err(ScanError::EngineResponderMissing)));
    }
}
