//! Strict single-frame extended-address ISO-TP response validation.
//! Only the classic CAN frame layout needed by the reference Toyota reads
//! is supported. Multi-frame traffic is deliberately rejected for now.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    UnsupportedProfile,
    UnexpectedSender,
    UnexpectedAddress,
    InvalidFrame,
    UnsupportedFrameType,
    InvalidLength,
    UnexpectedResponse,
    NegativeResponse { service: u8, code: u8 },
    InvalidSensorCount,
    InvalidSensorId,
    DuplicateSensorId,
    IncompleteSnapshot,
    InvalidSlot,
}

/// Input is a CAN identifier and its data bytes, not formatted ELM text.
/// No traffic is sent by this module.
pub fn single_frame(
    sender: u32,
    expected_sender: u32,
    address: u8,
    data: &[u8],
) -> Result<&[u8], ProtocolError> {
    if sender != expected_sender || sender > 0x7ff {
        return Err(ProtocolError::UnexpectedSender);
    }
    if !(3..=8).contains(&data.len()) {
        return Err(ProtocolError::InvalidFrame);
    }
    if data[0] != address {
        return Err(ProtocolError::UnexpectedAddress);
    }
    if data[1] & 0xf0 != 0 {
        return Err(ProtocolError::UnsupportedFrameType);
    }
    let size = usize::from(data[1] & 0x0f);
    if !(1..=6).contains(&size) || data.len() < size + 2 {
        return Err(ProtocolError::InvalidLength);
    }
    Ok(&data[2..2 + size])
}

pub(crate) fn read_response<'a>(
    payload: &'a [u8],
    service: u8,
    identifier: u8,
) -> Result<&'a [u8], ProtocolError> {
    if payload.first() == Some(&0x7f) {
        return match payload {
            [0x7f, rejected, code] if *rejected == service =>
                Err(ProtocolError::NegativeResponse { service, code: *code }),
            _ => Err(ProtocolError::UnexpectedResponse),
        };
    }
    let prefix = [service.checked_add(0x40).ok_or(ProtocolError::UnexpectedResponse)?, identifier];
    payload.strip_prefix(&prefix).ok_or(ProtocolError::UnexpectedResponse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_sender_address_and_truncation() {
        let frame = [0x2a, 4, 0x61, 6, 0x80, 0x80];
        assert_eq!(single_frame(0x758, 0x758, 0x2a, &frame),
            Ok(&frame[2..]));
        assert_eq!(single_frame(0x759, 0x758, 0x2a, &frame),
            Err(ProtocolError::UnexpectedSender));
        assert_eq!(single_frame(0x758, 0x758, 0x2b, &frame),
            Err(ProtocolError::UnexpectedAddress));
        assert_eq!(single_frame(0x758, 0x758, 0x2a, &frame[..5]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(single_frame(0x758, 0x758, 0x2a, &[0x2a, 0x10, 8]),
            Err(ProtocolError::UnsupportedFrameType));
    }
}
