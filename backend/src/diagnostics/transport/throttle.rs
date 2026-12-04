//! Separate read-only PCM emissions identity/fault scan. No CAN configuration changes.
use super::{can_text::parse_frames, exchange_capture, parse_protocol,
    PollPause, SERIAL_TIMEOUT};
use crate::service::throttle::live::TraceEntry;
use crate::{OBD, PAUSE_OBD_COUNT};
use crate::diagnostics::isotp::reassembly::{reassemble, Addressing};
use crate::service::throttle::identity::{self, Report};
use serialport::SerialPort;
use std::{collections::BTreeMap, sync::{Mutex, TryLockError}};

pub fn inspect_pcm(obd: &Mutex<OBD>) -> Result<Report, String> {
    let _pause = PollPause::new(&PAUSE_OBD_COUNT);
    let mut guard = match obd.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => return Err("Adapter busy; try again".into()),
        Err(TryLockError::Poisoned(_)) => return Err("Adapter lock poisoned".into()),
    };
    guard.inspect_throttle_pcm()
}

fn payloads(command: &str, response: &str) -> Result<BTreeMap<u32, Vec<u8>>, String> {
    let lines: Vec<&str> = response.lines().flat_map(|s| s.split('\r'))
        .map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(command) && *s != "SEARCHING...").collect();
    if lines == ["NO DATA"] { return Ok(BTreeMap::new()); }
    let frames = parse_frames(&lines.join("\n"), command).map_err(|e| format!("{e:?}"))?;
    let mut groups = BTreeMap::<u32, Vec<(u32, &[u8])>>::new();
    for frame in &frames {
        if !(0x7e8..=0x7ef).contains(&frame.sender) { return Err("Unexpected emissions responder".into()); }
        groups.entry(frame.sender).or_default().push((frame.sender, &frame.data));
    }
    groups.into_iter().map(|(id, frames)| {
        let a = reassemble(&frames, id, Addressing::Normal, 512).map_err(|e| format!("{id:03X}: {e:?}"))?;
        if !a.is_complete() { return Err(format!("Incomplete ISO-TP reply from {id:03X}")); }
        Ok((id, a.payload))
    }).collect()
}

/// Record every attempted exchange before decoding, including partial replies.
fn capture(port: &mut dyn SerialPort, command: &str, trace: &mut Vec<TraceEntry>,
    complete: &mut bool) -> Result<String, String>
{
    *complete = false;
    let mut bytes = Vec::new();
    let result = exchange_capture(port, format!("{command}\r").as_bytes(), &mut bytes);
    let response = String::from_utf8_lossy(&bytes).into_owned();
    trace.push(TraceEntry { command: command.into(), response: response.clone() });
    result.map_err(|e| format!("{e:?}"))?;
    *complete = true;
    Ok(response)
}

pub(crate) fn inspect_port(port: &mut dyn SerialPort) -> Report {
    let previous_timeout = port.timeout();
    let mut trace = Vec::new();
    let mut last_exchange_complete = false;
    let mut reconnect_required = false;
    let result = (|| {
        port.set_timeout(SERIAL_TIMEOUT).map_err(|e| e.to_string())?;
        let response = capture(port, "ATDPN", &mut trace, &mut last_exchange_complete)
            .map_err(|e| { reconnect_required = true; format!("ATDPN: {e}") })?;
        let protocol = parse_protocol(&response).map_err(|e| format!("ATDPN: {e:?}"))?;
        if protocol.0 != 6 { return Err("PCM scan requires active 11-bit/500 kbps CAN".into()); }
        identity::scan(|command| {
            let response = capture(port, command, &mut trace, &mut last_exchange_complete)
                .map_err(|e| { reconnect_required = true; e })?;
            let decoded = payloads(command, &response).map_err(|e| {
                // Incomplete or ambiguous framing may leave late CAN replies.
                reconnect_required = true;
                e
            })?;
            Ok((response, decoded))
        })
    })();
    // Never resume ordinary polling with unread bytes or an unrestored timeout.
    let mut cleanup_error = None;
    match port.bytes_to_read() {
        Ok(0) => (),
        Ok(_) => { reconnect_required = true; cleanup_error = Some("Unread adapter bytes after scan".to_owned()); }
        Err(e) => { reconnect_required = true; cleanup_error = Some(format!("Adapter state check failed: {e}")); }
    }
    if let Err(e) = port.set_timeout(previous_timeout) {
        reconnect_required = true;
        cleanup_error = Some(format!("Timeout restoration failed: {e}"));
    }
    let mut report = match result {
        Ok(report) => report,
        Err(error) => Report {
            queries: Vec::new(), trace: Vec::new(), relearn_enabled: false,
            error: Some(error), reconnect_required: false, last_exchange_complete: false,
        },
    };
    if let Some(error) = cleanup_error {
        report.error = Some(match report.error.take() {
            Some(original) => format!("{original}; {error}"),
            None => error,
        });
    }
    report.trace = trace;
    report.reconnect_required = reconnect_required;
    report.last_exchange_complete = last_exchange_complete;
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interleaved_frames_are_grouped_by_sender() {
        let p = payloads("0906", "7E8 10 0B 49 06 02 11 22 33\r7E9 03 49 06 00\r7E8 21 44 55 66 77 88").unwrap();
        assert_eq!(p[&0x7e8], [0x49, 6, 2, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
        assert_eq!(p[&0x7e9], [0x49, 6, 0]);
        assert!(payloads("0906", "7E8 10 0B 49 06 02 11 22 33").is_err());
        assert!(payloads("03", "NO DATA\r7E8 02 43 00").is_err());
        assert!(payloads("03", "NO DATA").unwrap().is_empty());
    }
}
