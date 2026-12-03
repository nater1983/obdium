//! Strict parser for header-bearing space-separated 11-bit ELM CAN lines.
//! Requires ATH1, ATS1, ATD0, CAF0. It never accepts adapter status text as
//! frames. The original transcript remains available when parsing fails.

use super::TransportError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CanFrame {
    pub(crate) sender: u32,
    pub(crate) data: Vec<u8>,
}

pub(crate) fn parse_frames(response: &str, command: &str) -> Result<Vec<CanFrame>, TransportError> {
    let mut lines = response.split(['\r', '\n']).map(str::trim).filter(|s| !s.is_empty()).peekable();
    if lines.peek().is_some_and(|s| s.eq_ignore_ascii_case(command)) { lines.next(); }
    let mut frames = Vec::new();
    for line in lines {
        if frames.len() == 80 { return Err(TransportError::ResponseTooLarge); }
        let mut tokens = line.split_whitespace();
        let header = tokens.next().ok_or(TransportError::UnexpectedReply)?;
        if header.len() != 3 || !header.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(TransportError::UnexpectedReply);
        }
        let sender = u32::from_str_radix(header, 16).map_err(|_| TransportError::UnexpectedReply)?;
        if sender > 0x7ff { return Err(TransportError::UnexpectedReply); }
        let mut data = Vec::new();
        for token in tokens {
            if token.len() != 2 || !token.bytes().all(|b| b.is_ascii_hexdigit()) || data.len() == 8 {
                return Err(TransportError::UnexpectedReply);
            }
            data.push(u8::from_str_radix(token, 16).map_err(|_| TransportError::UnexpectedReply)?);
        }
        if data.is_empty() { return Err(TransportError::UnexpectedReply); }
        frames.push(CanFrame { sender, data });
    }
    if frames.is_empty() { return Err(TransportError::UnexpectedReply); }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_echo_and_multiple_frames() {
        let frames = parse_frames("021A87\r500 10 08 5A 87 01 02 03 04\r500 21 05 06\r", "021A87").unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].data, [0x21, 5, 6]);
    }

    #[test]
    fn rejects_mixed_status_and_invalid_frame() {
        for reply in ["NO DATA", "500 01 01\rBUFFER FULL", "18DAF110 01 01", "800 01 01", "500", "500 0 01", "500 01 GG", "500 01 01 01 01 01 01 01 01 01"] {
            assert!(parse_frames(reply, "021A87").is_err(), "{reply}");
        }
        assert_eq!(parse_frames(&"500 01 01\r".repeat(81), "021A87"), Err(TransportError::ResponseTooLarge));
    }
}
