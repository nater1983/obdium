//! Read-only SAE J1979 CAN emissions fault decoding. No DTC clear operation.
//! An empty emissions list is not proof that manufacturer-specific ETC faults are absent.

pub(crate) fn decode_monitor(pdu: &[u8]) -> Result<Vec<String>, String> {
    if pdu.len() != 6 || pdu[..2] != [0x41, 1] { return Err("Invalid monitor status reply".into()); }
    Ok(vec![format!("MIL: {}", if pdu[2] & 0x80 != 0 { "on" } else { "off" }),
        format!("Reported emissions DTC count: {}", pdu[2] & 0x7f)])
}

pub(crate) fn decode_codes(pdu: &[u8], sid: u8) -> Result<Vec<String>, String> {
    if pdu.len() < 2 || pdu[0] != sid || pdu.len() != 2 + usize::from(pdu[1]) * 2 {
        return Err("Unexpected DTC response service, count or length".into());
    }
    pdu[2..].chunks_exact(2).map(|pair| {
        if pair == [0, 0] { return Err("Zero DTC in nonempty response".into()); }
        let family = ['P', 'C', 'B', 'U'][usize::from(pair[0] >> 6)];
        Ok(format!("{family}{}{:X}{:02X}", (pair[0] >> 4) & 3, pair[0] & 15, pair[1]))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_and_code_decoding() {
        assert!(decode_codes(&[0x43, 0], 0x43).unwrap().is_empty());
        assert_eq!(decode_codes(&[0x43, 2, 0x21, 0x35, 0xc1, 0x58], 0x43).unwrap(), ["P2135", "U0158"]);
        assert!(decode_codes(&[0x43, 2, 0x21, 0x35], 0x43).is_err());
        assert!(decode_codes(&[0x47, 0], 0x43).is_err());
        assert!(decode_codes(&[0x43, 1, 0, 0], 0x43).is_err());
    }
}
