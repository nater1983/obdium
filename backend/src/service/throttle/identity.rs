//! Standard emissions identification; no proprietary PCM routine or write.
//! An emissions responder and its calibration are not a verified relearn profile.
use serde::Serialize;
use std::collections::BTreeMap;
use super::live::TraceEntry;
use super::faults::{decode_codes, decode_monitor};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observation {
    pub responder: String,
    pub values: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub command: String,
    pub name: &'static str,
    pub state: &'static str,
    pub responders: Vec<Observation>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub queries: Vec<Query>,
    pub trace: Vec<TraceEntry>,
    pub relearn_enabled: bool,
    pub error: Option<String>,
    pub reconnect_required: bool,
    pub last_exchange_complete: bool,
}

type Replies = BTreeMap<u32, Vec<u8>>;

fn bitmap(pdu: &[u8], service: u8) -> Result<u32, String> {
    if pdu.len() != 6 || pdu[..2] != [service, 0] {
        return Err("Invalid support bitmap".into());
    }
    Ok(u32::from_be_bytes([pdu[2], pdu[3], pdu[4], pdu[5]]))
}

fn info(pdu: &[u8], pid: u8) -> Result<Vec<String>, String> {
    let width = match pid { 4 => 16, 6 => 4, 10 => 20, _ => return Err("Unknown information PID".into()) };
    if pdu.len() < 3 || pdu[..2] != [0x49, pid] {
        return Err("Unexpected information reply".into());
    }
    let count = usize::from(pdu[2]);
    if count == 0 || pdu.len() != 3 + count * width {
        return Err("Invalid information record count or length".into());
    }
    pdu[3..].chunks_exact(width).map(|record| {
        if pid == 6 {
            return Ok(record.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(""));
        }
        let end = record.iter().rposition(|b| *b != 0 && *b != b' ').map_or(0, |i| i + 1);
        if end == 0 || !record[..end].iter().all(|b| (0x20..=0x7e).contains(b)) {
            return Err("Invalid ASCII identification record".into());
        }
        Ok(String::from_utf8_lossy(&record[..end]).into_owned())
    }).collect()
}

fn observe(command: &str, name: &'static str, replies: Replies,
    decode: impl Fn(&[u8]) -> Result<Vec<String>, String>) -> Result<Query, String>
{
    let mut responders = Vec::new();
    for (id, pdu) in replies {
        responders.push(Observation { responder: format!("{id:03X}"),
            values: decode(&pdu).map_err(|e| format!("{command} from {id:03X}: {e}"))? });
    }
    let state = if responders.iter().any(|r| r.responder == "7E8") { "engine response" }
        else if responders.is_empty() { "no data" } else { "engine response missing" };
    Ok(Query { command: command.into(), name, state, responders })
}

fn skipped(command: &str, name: &'static str, state: &'static str) -> Query {
    Query { command: command.into(), name, state, responders: Vec::new() }
}

/// Transport supplies complete, separated ISO-TP PDUs and the original adapter text.
/// Only fixed standardized reads are issued. A malformed reply aborts the scan.
pub(crate) fn scan(mut exchange: impl FnMut(&str) -> Result<(String, Replies), String>) -> Result<Report, String> {
    let mut trace = Vec::new();
    let mut query = |command: &str| {
        let (response, replies) = exchange(command).map_err(|e| format!("{command}: {e}"))?;
        trace.push(TraceEntry { command: command.into(), response });
        Ok::<Replies, String>(replies)
    };
    let mut queries = Vec::new();
    let support = query("0900")?;
    let engine = support.get(&0x7e8).map(|pdu| bitmap(pdu, 0x49)).transpose()?;
    queries.push(observe("0900", "Vehicle information support", support,
        |pdu| Ok(vec![format!("{:08X}", bitmap(pdu, 0x49)?)]))?);
    for (command, pid, name) in [("0904", 4, "Calibration ID"), ("0906", 6, "Calibration verification number"), ("090A", 10, "ECU name")] {
        let state = match engine {
            Some(bits) if bits & (1u32 << (32 - pid)) != 0 => None,
            Some(_) => Some("not advertised by engine"),
            None => Some("engine support unknown"),
        };
        queries.push(if let Some(state) = state { skipped(command, name, state) }
            else { observe(command, name, query(command)?, |pdu| info(pdu, pid))? });
    }

    let support = query("0100")?;
    let engine = support.get(&0x7e8).map(|pdu| bitmap(pdu, 0x41)).transpose()?;
    queries.push(observe("0100", "Current data support", support,
        |pdu| Ok(vec![format!("{:08X}", bitmap(pdu, 0x41)?)]))?);
    queries.push(match engine {
        Some(bits) if bits & 0x80000000 != 0 =>
            observe("0101", "MIL and emissions DTC count", query("0101")?, decode_monitor)?,
        Some(_) => skipped("0101", "MIL and emissions DTC count", "not advertised by engine"),
        None => skipped("0101", "MIL and emissions DTC count", "engine support unknown"),
    });
    for (command, sid, name) in [("03", 0x43, "Stored emissions DTCs"),
        ("07", 0x47, "Pending emissions DTCs"), ("0A", 0x4a, "Permanent emissions DTCs")] {
        queries.push(observe(command, name, query(command)?, |pdu| decode_codes(pdu, sid))?);
    }
    Ok(Report { queries, trace, relearn_enabled: false, error: None,
        reconnect_required: false, last_exchange_complete: true })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibration_records_have_exact_length() {
        let mut pdu = vec![0x49, 4, 1];
        pdu.extend_from_slice(b"TEST-CAL-ID     ");
        assert_eq!(info(&pdu, 4).unwrap(), ["TEST-CAL-ID"]);
        pdu.pop();
        assert!(info(&pdu, 4).is_err());
        assert_eq!(info(&[0x49, 6, 1, 0x12, 0x34, 0xab, 0xcd], 6).unwrap(), ["1234ABCD"]);
    }
    #[test]
    fn no_engine_support_never_queries_identity_items() {
        let mut commands = Vec::new();
        let report = scan(|cmd| {
            commands.push(cmd.to_owned());
            Ok(("NO DATA".into(), BTreeMap::new()))
        }).unwrap();
        assert_eq!(commands, ["0900", "0100", "03", "07", "0A"]);
        assert_eq!(report.queries[1].state, "engine support unknown");
        assert_eq!(report.queries.last().unwrap().state, "no data");
        assert!(!report.relearn_enabled);
    }
}
