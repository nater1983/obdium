//! Separate read-only PCM emissions identity/fault scan. No CAN configuration changes.
use super::{can_text::parse_frames, exchange, exchange_capture, parse_protocol,
    AdapterQuery, PollPause, SERIAL_TIMEOUT};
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

pub(crate) fn inspect_port(port: &mut dyn SerialPort) -> Result<Report, String> {
    let previous_timeout = port.timeout();
    let result = (|| {
        port.set_timeout(SERIAL_TIMEOUT).map_err(|e| e.to_string())?;
        let protocol = exchange(port, AdapterQuery::ProtocolNumber)
            .and_then(|response| parse_protocol(&response)).map_err(|e| format!("{e:?}"))?;
        if protocol.0 != 6 { return Err("PCM scan requires active 11-bit/500 kbps CAN".into()); }
        identity::scan(|command| {
            let mut bytes = Vec::new();
            exchange_capture(port, format!("{command}\r").as_bytes(), &mut bytes).map_err(|e| format!("{e:?}"))?;
            let response = String::from_utf8(bytes).map_err(|_| "Invalid adapter text".to_owned())?;
            let decoded = payloads(command, &response)?;
            Ok((response, decoded))
        })
    })();
    port.set_timeout(previous_timeout).map_err(|e| format!("Timeout restoration failed: {e}"))?;
    result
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
