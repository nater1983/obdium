//! Shared exclusive adapter inspection and offline CAN configuration planning.
//! The separate one-shot experimental probe closes the connection after use.

// Offline configuration transaction foundation; production wiring is deferred.
#[allow(dead_code)]
mod configuration;
mod can_text;
pub mod probe;
pub mod throttle;

use crate::{OBD, PAUSE_OBD_COUNT};
use serialport::SerialPort;
use std::{
    io::{self, Read},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Mutex, TryLockError,
    },
    time::{Duration, Instant},
};

const RESPONSE_LIMIT: usize = 4096;
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(2);
const SERIAL_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Busy,
    Poisoned,
    NoConnection,
    ReplayOrRecording,
    Unsynchronized,
    UnknownConfiguration,
    InvalidConfiguration,
    Io(String),
    Timeout,
    UnexpectedEof,
    ResponseTooLarge,
    UnexpectedReply,
    RestorationFailed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterIdentity {
    pub version: String,
    pub protocol: u8,
    pub automatic: bool,
}

struct PollPause<'a>(&'a AtomicUsize);

impl<'a> PollPause<'a> {
    fn new(counter: &'a AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::AcqRel);
        Self(counter)
    }
}

impl Drop for PollPause<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Worker-only API. Supply the same mutex used by ordinary OBD requests.
/// The active-connection registry must not be held by the caller.
/// No handler is wired to the frontend or MCP in this phase.
pub fn inspect_adapter(obd: &Mutex<OBD>) -> Result<AdapterIdentity, TransportError> {
    let _pause = PollPause::new(&PAUSE_OBD_COUNT);
    let mut guard = match obd.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => return Err(TransportError::Busy),
        Err(TryLockError::Poisoned(_)) => return Err(TransportError::Poisoned),
    };
    guard.inspect_service_adapter()
}

/// One-shot read-only scan under the same mutex and polling pause as TPMS.
pub fn scan_throttle(obd: &Mutex<OBD>) -> Result<crate::service::throttle::live::Snapshot, String> {
    let _pause = PollPause::new(&PAUSE_OBD_COUNT);
    let mut guard = match obd.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::WouldBlock) => return Err("Adapter busy; try again".into()),
        Err(TryLockError::Poisoned(_)) => return Err("Adapter lock poisoned".into()),
    };
    guard.scan_throttle_adapter()
}

/// Use existing bounded exchange. Do not change CAN addressing or framing.
pub(crate) fn throttle_port(port: &mut dyn SerialPort) -> Result<crate::service::throttle::live::Snapshot, String> {
    use crate::service::throttle::live::{scan, ScanError};
    let previous_timeout = port.timeout();
    let result = (|| {
        port.set_timeout(SERIAL_TIMEOUT).map_err(|e| e.to_string())?;
        let protocol = exchange(port, AdapterQuery::ProtocolNumber)
            .and_then(|response| parse_protocol(&response)).map_err(|e| format!("{e:?}"))?;
        if protocol.0 != 6 {
            return Err("Throttle scan currently requires active ISO 15765-4 CAN 11-bit/500 kbps".into());
        }
        scan(|command| {
            let mut response = Vec::new();
            exchange_capture(port, format!("{command}\r").as_bytes(), &mut response)
                .map_err(|e| ScanError::Transport(format!("{e:?}")))?;
            String::from_utf8(response).map_err(|_| ScanError::UnexpectedReply)
        }).map_err(|e| match e {
            ScanError::Transport(message) => message,
            other => format!("{other:?}"),
        })
    })();
    port.set_timeout(previous_timeout).map_err(|e| format!("Timeout restoration failed: {e}"))?;
    result
}

fn io_error(error: impl std::fmt::Display) -> TransportError {
    TransportError::Io(error.to_string())
}

fn read_prompt<R: Read + ?Sized>(
    reader: &mut R,
    timeout: Duration,
) -> Result<String, TransportError> {
    let mut response = Vec::new();
    read_prompt_into(reader, timeout, &mut response)?;
    String::from_utf8(response).map_err(|_| TransportError::UnexpectedReply)
}

fn read_prompt_into<R: Read + ?Sized>(reader: &mut R, timeout: Duration, response: &mut Vec<u8>) -> Result<(), TransportError> {
    let start = Instant::now();
    let mut buffer = [0; 64];
    loop {
        if start.elapsed() >= timeout {
            return Err(TransportError::Timeout);
        }
        match reader.read(&mut buffer) {
            Ok(0) => return Err(TransportError::UnexpectedEof),
            Ok(n) => {
                for (index, &byte) in buffer[..n].iter().enumerate() {
                    if byte == b'>' {
                        if buffer[index + 1..n].iter().any(|b| !b.is_ascii_whitespace()) {
                            return Err(TransportError::UnexpectedReply);
                        }
                        return Ok(());
                    }
                    if !byte.is_ascii() || (byte.is_ascii_control() && !byte.is_ascii_whitespace()) {
                        return Err(TransportError::UnexpectedReply);
                    }
                    if response.len() == RESPONSE_LIMIT {
                        return Err(TransportError::ResponseTooLarge);
                    }
                    response.push(byte);
                }
            }
            Err(error) if matches!(error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) => continue,
            Err(error) => return Err(io_error(error)),
        }
    }
}

fn reply_line<'a>(response: &'a str, command: &str) -> Result<&'a str, TransportError> {
    let mut lines = response.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty());
    let mut line = lines.next().ok_or(TransportError::UnexpectedReply)?;
    if line.eq_ignore_ascii_case(command) {
        line = lines.next().ok_or(TransportError::UnexpectedReply)?;
    }
    if lines.next().is_some() {
        return Err(TransportError::UnexpectedReply);
    }
    Ok(line)
}

fn parse_version(response: &str) -> Result<String, TransportError> {
    let line = reply_line(response, "ATI")?;
    let version = line.strip_prefix("ELM327 v").ok_or(TransportError::UnexpectedReply)?;
    let (major, minor) = version.split_once('.').ok_or(TransportError::UnexpectedReply)?;
    if major.is_empty() || minor.is_empty()
        || !major.bytes().all(|b| b.is_ascii_digit())
        || !minor.as_bytes()[0].is_ascii_digit()
        || !minor.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err(TransportError::UnexpectedReply);
    }
    Ok(line.to_owned())
}

fn parse_protocol(response: &str) -> Result<(u8, bool), TransportError> {
    let line = reply_line(response, "ATDPN")?;
    let (number, automatic) = match line.as_bytes() {
        [_] => (line, false),
        [b'A', _] => (&line[1..], true),
        _ => return Err(TransportError::UnexpectedReply),
    };
    let protocol = u8::from_str_radix(number, 16).map_err(|_| TransportError::UnexpectedReply)?;
    if protocol > 0x0c {
        return Err(TransportError::UnexpectedReply);
    }
    Ok((protocol, automatic))
}

#[derive(Clone, Copy)]
enum AdapterQuery {
    Identify,
    ProtocolNumber,
}

impl AdapterQuery {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Identify => b"ATI\r",
            Self::ProtocolNumber => b"ATDPN\r",
        }
    }
}

fn exchange(port: &mut dyn SerialPort, query: AdapterQuery) -> Result<String, TransportError> {
    let mut response = Vec::new();
    exchange_capture(port, query.bytes(), &mut response)?;
    String::from_utf8(response).map_err(|_| TransportError::UnexpectedReply)
}

fn exchange_capture(port: &mut dyn SerialPort, bytes: &[u8], response: &mut Vec<u8>) -> Result<(), TransportError> {
    // Do not discard unresolved replies left by ordinary polling.
    if port.bytes_to_read().map_err(io_error)? != 0 {
        return Err(TransportError::Unsynchronized);
    }
    let mut remaining = bytes;
    let start = Instant::now();
    while !remaining.is_empty() {
        if start.elapsed() >= RESPONSE_TIMEOUT {
            return Err(TransportError::Timeout);
        }
        match port.write(remaining) {
            Ok(0) => return Err(TransportError::UnexpectedEof),
            Ok(n) => remaining = &remaining[n..],
            Err(error) if matches!(error.kind(), io::ErrorKind::Interrupted
                | io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => continue,
            Err(error) => return Err(io_error(error)),
        }
    }
    read_prompt_into(port, RESPONSE_TIMEOUT, response)
}

/// Raw ATI only, using the same bounded prompt exchange as TPMS inspection.
pub(crate) fn identify_port(port: &mut dyn SerialPort) -> Result<String, TransportError> {
    let previous_timeout = port.timeout();
    let result = (|| {
        port.set_timeout(SERIAL_TIMEOUT).map_err(io_error)?;
        exchange(port, AdapterQuery::Identify)
    })();
    port.set_timeout(previous_timeout)
        .map_err(|error| TransportError::RestorationFailed(error.to_string()))?;
    result
}

pub(crate) fn inspect_port(port: &mut dyn SerialPort) -> Result<AdapterIdentity, TransportError> {
    let previous_timeout = port.timeout();
    let result = (|| {
        port.set_timeout(SERIAL_TIMEOUT).map_err(io_error)?;
        let version = parse_version(&exchange(port, AdapterQuery::Identify)?)?;
        let (protocol, automatic) = parse_protocol(&exchange(port, AdapterQuery::ProtocolNumber)?)?;
        Ok(AdapterIdentity { version, protocol, automatic })
    })();
    // No ELM settings change. Restore the host timeout even on failure.
    port.set_timeout(previous_timeout)
        .map_err(|error| TransportError::RestorationFailed(error.to_string()))?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn pause_guard_preserves_nested_pause() {
        let counter = AtomicUsize::new(1);
        {
            let _guard = PollPause::new(&counter);
            assert_eq!(counter.load(Ordering::Acquire), 2);
        }
        assert_eq!(counter.load(Ordering::Acquire), 1);
    }

    #[test]
    fn busy_mutex_is_not_queued() {
        let obd = Mutex::new(OBD::new());
        let _guard = obd.lock().unwrap();
        assert_eq!(inspect_adapter(&obd), Err(TransportError::Busy));
    }

    #[test]
    fn disconnected_and_demo_connections_are_rejected() {
        let obd = Mutex::new(OBD::new());
        assert_eq!(inspect_adapter(&obd), Err(TransportError::NoConnection));
        obd.lock().unwrap().connect("DEMO MODE", 38400, 0).unwrap();
        assert_eq!(inspect_adapter(&obd), Err(TransportError::ReplayOrRecording));
    }

    #[test]
    fn prompt_required_and_response_bounded() {
        let mut good = Cursor::new(b"ELM327 v1.5\r>");
        assert_eq!(read_prompt(&mut good, RESPONSE_TIMEOUT).unwrap(), "ELM327 v1.5\r");
        let mut partial = Cursor::new(b"ELM327 v1.5");
        assert_eq!(read_prompt(&mut partial, RESPONSE_TIMEOUT), Err(TransportError::UnexpectedEof));
        let mut trailing = Cursor::new(b"OK>STALE");
        assert_eq!(read_prompt(&mut trailing, RESPONSE_TIMEOUT), Err(TransportError::UnexpectedReply));
        let mut oversized = Cursor::new(vec![b'A'; RESPONSE_LIMIT + 1]);
        assert_eq!(read_prompt(&mut oversized, RESPONSE_TIMEOUT), Err(TransportError::ResponseTooLarge));
    }

    #[test]
    fn parses_only_expected_adapter_replies() {
        assert_eq!(parse_version("ATI\rELM327 v1.5").unwrap(), "ELM327 v1.5");
        assert_eq!(parse_version("OK"), Err(TransportError::UnexpectedReply));
        assert_eq!(parse_version("ELM327 v1.5\rOK"), Err(TransportError::UnexpectedReply));
        assert_eq!(parse_protocol("ATDPN\rA6"), Ok((6, true)));
        assert_eq!(parse_protocol("6"), Ok((6, false)));
        assert_eq!(parse_protocol("A"), Ok((10, false)));
        assert_eq!(parse_protocol("?"), Err(TransportError::UnexpectedReply));
        assert_eq!(parse_protocol("A6\rOK"), Err(TransportError::UnexpectedReply));
        assert_eq!(parse_protocol("F"), Err(TransportError::UnexpectedReply));
    }
}
