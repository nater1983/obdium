//! Bounded, passive reassembly of classic CAN ISO-TP responses.
//! The caller owns timing, filtering, flow control and transport integrity.
//! CAN FD, 32-bit lengths, remote/error frames and 29-bit IDs are excluded.

use super::{normal_single_frame, single_frame, ProtocolError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressing {
    Normal,
    Extended(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReassemblyError {
    Protocol(ProtocolError),
    Empty,
    LengthLimit,
    UnexpectedSequence { expected: u8, actual: u8 },
    TrailingFrame,
}

impl From<ProtocolError> for ReassemblyError {
    fn from(value: ProtocolError) -> Self { Self::Protocol(value) }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assembly {
    pub declared_length: usize,
    pub payload: Vec<u8>,
}

impl Assembly {
    pub fn is_complete(&self) -> bool {
        self.payload.len() == self.declared_length
    }
}

fn frame_data(sender: u32, expected: u32, addressing: Addressing, data: &[u8])
    -> Result<&[u8], ProtocolError>
{
    if sender != expected || sender > 0x7ff {
        return Err(ProtocolError::UnexpectedSender);
    }
    if !(2..=8).contains(&data.len()) {
        return Err(ProtocolError::InvalidFrame);
    }
    match addressing {
        Addressing::Normal => Ok(data),
        Addressing::Extended(address) => {
            if data[0] != address { return Err(ProtocolError::UnexpectedAddress); }
            if data.len() < 3 { return Err(ProtocolError::InvalidFrame); }
            Ok(&data[1..])
        }
    }
}

/// Reassemble one response, without issuing flow control or exposing a
/// partial payload as complete. Reject interleaved senders, skipped/duplicate
/// sequence numbers, short non-final frames, and frames after completion.
/// The caller must supply only frames from a single bounded transaction.
pub fn reassemble(
    frames: &[(u32, &[u8])],
    expected_sender: u32,
    addressing: Addressing,
    max_payload: usize,
) -> Result<Assembly, ReassemblyError> {
    let &(sender, first) = frames.first().ok_or(ReassemblyError::Empty)?;
    let data = frame_data(sender, expected_sender, addressing, first)?;
    let capacity = match addressing { Addressing::Normal => 8, Addressing::Extended(_) => 7 };
    match data[0] >> 4 {
        0 => {
            let pdu = match addressing {
                Addressing::Normal => normal_single_frame(sender, expected_sender, first)?,
                Addressing::Extended(address) => single_frame(sender, expected_sender, address, first)?,
            };
            if pdu.len() > max_payload { return Err(ReassemblyError::LengthLimit); }
            if frames.len() != 1 { return Err(ReassemblyError::TrailingFrame); }
            Ok(Assembly { declared_length: pdu.len(), payload: pdu.to_vec() })
        }
        1 => {
            if data.len() != capacity { return Err(ProtocolError::InvalidFrame.into()); }
            let declared_length = (usize::from(data[0] & 0x0f) << 8) | usize::from(data[1]);
            if declared_length < capacity { return Err(ProtocolError::InvalidLength.into()); }
            if declared_length > max_payload { return Err(ReassemblyError::LengthLimit); }
            let mut payload = Vec::with_capacity(declared_length);
            payload.extend_from_slice(&data[2..]);
            let mut expected_sequence = 1;
            for &(sender, frame) in &frames[1..] {
                if payload.len() == declared_length { return Err(ReassemblyError::TrailingFrame); }
                let data = frame_data(sender, expected_sender, addressing, frame)?;
                if data[0] >> 4 != 2 { return Err(ProtocolError::UnsupportedFrameType.into()); }
                let actual = data[0] & 0x0f;
                if actual != expected_sequence {
                    return Err(ReassemblyError::UnexpectedSequence { expected: expected_sequence, actual });
                }
                let remaining = declared_length - payload.len();
                let available = data.len() - 1;
                let required = remaining.min(capacity - 1);
                if available < required { return Err(ProtocolError::InvalidLength.into()); }
                payload.extend_from_slice(&data[1..1 + required]);
                expected_sequence = (expected_sequence + 1) & 0x0f;
            }
            Ok(Assembly { declared_length, payload })
        }
        _ => Err(ProtocolError::UnsupportedFrameType.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: u32 = 0x500;
    const FIRST: [u8; 8] = [0x10, 0x10, 0x5a, 0x87, 1, 2, 3, 4];
    const SECOND: [u8; 8] = [0x21, 5, 6, 7, 8, 9, 10, 11];
    const LAST: [u8; 8] = [0x22, 12, 13, 14, 0xee, 0xee, 0xee, 0xee];

    #[test]
    fn normal_multiframe_excludes_padding() {
        let a = reassemble(&[(ID, &FIRST), (ID, &SECOND), (ID, &LAST)], ID, Addressing::Normal, 512).unwrap();
        assert!(a.is_complete());
        assert_eq!(a.payload, [0x5a, 0x87, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
    }

    #[test]
    fn partial_capture_is_not_complete() {
        let a = reassemble(&[(ID, &FIRST), (ID, &SECOND)], ID, Addressing::Normal, 512).unwrap();
        assert!(!a.is_complete());
        assert_eq!(a.declared_length, 16);
        assert_eq!(a.payload.len(), 13);
    }

    #[test]
    fn extended_address_and_short_final_frame() {
        let a = reassemble(&[(0x758, &[0x2a, 0x10, 8, 1, 2, 3, 4, 5]),
            (0x758, &[0x2a, 0x21, 6, 7, 8])], 0x758, Addressing::Extended(0x2a), 512).unwrap();
        assert!(a.is_complete());
        assert_eq!(a.payload, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn rejects_interleaved_sender_and_wrong_address() {
        assert_eq!(reassemble(&[(ID, &FIRST), (0x501, &SECOND)], ID, Addressing::Normal, 512),
            Err(ReassemblyError::Protocol(ProtocolError::UnexpectedSender)));
        assert_eq!(reassemble(&[(ID, &[0x2a, 0x10, 8, 1, 2, 3, 4, 5]),
            (ID, &[0x2b, 0x21, 6, 7, 8])], ID, Addressing::Extended(0x2a), 512),
            Err(ReassemblyError::Protocol(ProtocolError::UnexpectedAddress)));
    }

    #[test]
    fn rejects_missing_duplicate_and_short_frames() {
        assert_eq!(reassemble(&[(ID, &FIRST), (ID, &LAST)], ID, Addressing::Normal, 512),
            Err(ReassemblyError::UnexpectedSequence { expected: 1, actual: 2 }));
        assert_eq!(reassemble(&[(ID, &FIRST), (ID, &SECOND), (ID, &SECOND)], ID, Addressing::Normal, 512),
            Err(ReassemblyError::UnexpectedSequence { expected: 2, actual: 1 }));
        assert_eq!(reassemble(&[(ID, &FIRST), (ID, &[0x21, 1, 2])], ID, Addressing::Normal, 512),
            Err(ReassemblyError::Protocol(ProtocolError::InvalidLength)));
    }

    #[test]
    fn rejects_over_limit_and_extra_frames() {
        assert_eq!(reassemble(&[(ID, &FIRST)], ID, Addressing::Normal, 15), Err(ReassemblyError::LengthLimit));
        assert_eq!(reassemble(&[(ID, &FIRST), (ID, &SECOND), (ID, &LAST), (ID, &LAST)], ID, Addressing::Normal, 512),
            Err(ReassemblyError::TrailingFrame));
        assert_eq!(reassemble(&[(ID, &[2, 1, 2]), (ID, &[2, 1, 2])], ID, Addressing::Normal, 512),
            Err(ReassemblyError::TrailingFrame));
        assert_eq!(reassemble(&[(ID, &[0x10, 0, 0, 0, 0, 0, 0, 0])], ID, Addressing::Normal, 512),
            Err(ReassemblyError::Protocol(ProtocolError::InvalidLength)));
    }

    #[test]
    fn sequence_wraps_from_f_to_zero() {
        let mut raw = vec![[0x10, 118, 0, 0, 0, 0, 0, 0]];
        for seq in 1..=16 {
            raw.push([0x20 | (seq & 0x0f), seq, seq, seq, seq, seq, seq, seq]);
        }
        let frames: Vec<_> = raw.iter().map(|f| (ID, f.as_slice())).collect();
        let a = reassemble(&frames, ID, Addressing::Normal, 512).unwrap();
        assert!(a.is_complete());
        assert_eq!(a.payload.len(), 118);
        assert_eq!(&a.payload[111..], &[16; 7]);
    }
}
