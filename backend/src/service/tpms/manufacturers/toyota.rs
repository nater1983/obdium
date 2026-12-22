//! Offline read codec for the reference Toyota legacy CAN profile.
//! The upstream reference reports observations on a 2023 C-HR and a 2022
//! Corolla. This does not establish compatibility for other variants.
//! No UDS profile, diagnostic sessions or registration writes are enabled.

use super::super::protocol::{read_response, single_frame, ProtocolError};

pub const REQUEST_CAN_ID: u32 = 0x750;
pub const RESPONSE_CAN_ID: u32 = 0x758;
pub const EXTENDED_ADDRESS: u8 = 0x2a;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorId(u32);

impl SensorId {
    pub(crate) fn from_data(data: &[u8]) -> Result<Self, ProtocolError> {
        let bytes: [u8; 4] = data.try_into().map_err(|_| ProtocolError::InvalidLength)?;
        // The observed Toyota profile uses the low 28 bits of the returned ID.
        let id = u32::from_be_bytes(bytes) & 0x0fff_ffff;
        if id == 0 || id == 0x0fff_ffff {
            return Err(ProtocolError::InvalidSensorId);
        }
        Ok(Self(id))
    }

    pub(crate) fn value(self) -> u32 { self.0 }

    pub fn as_hex(self) -> String {
        format!("{:08X}", self.0)
    }
}

fn data_for(sender: u32, frame: &[u8], identifier: u8) -> Result<&[u8], ProtocolError> {
    let payload = single_frame(sender, RESPONSE_CAN_ID, EXTENDED_ADDRESS, frame)?;
    read_response(payload, 0x21, identifier)
}

/// Decode the observed two-byte count response. Reject unknown layouts.
pub fn decode_count(sender: u32, frame: &[u8]) -> Result<usize, ProtocolError> {
    decode_count_data(data_for(sender, frame, 0x06)?)
}

pub(crate) fn decode_count_data(data: &[u8]) -> Result<usize, ProtocolError> {
    if data.len() != 2 {
        return Err(ProtocolError::InvalidLength);
    }
    match (data[0] & 0xe0) >> 5 {
        4 => Ok(4),
        5 => Ok(5),
        _ => Err(ProtocolError::InvalidSensorCount),
    }
}

/// The slot is a registered storage slot (1–5), not a wheel position.
pub fn decode_sensor_id(
    slot: usize,
    sender: u32,
    frame: &[u8],
) -> Result<SensorId, ProtocolError> {
    if !(1..=5).contains(&slot) {
        return Err(ProtocolError::InvalidSlot);
    }
    SensorId::from_data(data_for(sender, frame, 0x0e + slot as u8)?)
}

/// Complete and ordered snapshot, suitable for later backup/verification.
/// Construct only after the count and every registered slot have been read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    ids: Vec<SensorId>,
}

impl Snapshot {
    pub fn new(count: usize, ids: Vec<SensorId>) -> Result<Self, ProtocolError> {
        if !(4..=5).contains(&count) {
            return Err(ProtocolError::InvalidSensorCount);
        }
        if count != ids.len() {
            return Err(ProtocolError::IncompleteSnapshot);
        }
        for (index, id) in ids.iter().enumerate() {
            if ids[..index].contains(id) {
                return Err(ProtocolError::DuplicateSensorId);
            }
        }
        Ok(Self { ids })
    }

    pub fn ids(&self) -> &[SensorId] {
        &self.ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(slot: u8, id: u32) -> [u8; 8] {
        let b = id.to_be_bytes();
        [0x2a, 6, 0x61, 0x0e + slot, b[0], b[1], b[2], b[3]]
    }

    #[test]
    fn decodes_documented_count_and_id_layouts() {
        assert_eq!(decode_count(0x758, &[0x2a, 4, 0x61, 6, 0x80, 0x80]), Ok(4));
        assert_eq!(decode_count(0x758, &[0x2a, 4, 0x61, 6, 0xa0, 0x80]), Ok(5));
        assert_eq!(decode_sensor_id(1, 0x758, &frame(1, 0x01a2_b3c4))
            .unwrap().as_hex(), "01A2B3C4");
    }

    #[test]
    fn rejects_unexpected_count_layout_and_value() {
        assert_eq!(decode_count(0x758, &[0x2a, 3, 0x61, 6, 0x80]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(decode_count(0x758, &[0x2a, 4, 0x61, 6, 0x60, 0x80]),
            Err(ProtocolError::InvalidSensorCount));
    }

    #[test]
    fn rejects_wrong_identifier_and_negative_response() {
        assert_eq!(decode_sensor_id(2, 0x758, &frame(1, 0x01a2_b3c4)),
            Err(ProtocolError::UnexpectedResponse));
        assert_eq!(decode_count(0x758, &[0x2a, 3, 0x7f, 0x21, 0x11]),
            Err(ProtocolError::NegativeResponse { service: 0x21, code: 0x11 }));
        assert_eq!(decode_count(0x758, &[0x2a, 3, 0x7f, 0x21, 0x78]),
            Err(ProtocolError::NegativeResponse { service: 0x21, code: 0x78 }));
    }

    #[test]
    fn rejects_empty_sentinels_and_invalid_slots() {
        for id in [0, 0x0fff_ffff, 0xffff_ffff] {
            assert_eq!(decode_sensor_id(1, 0x758, &frame(1, id)),
                Err(ProtocolError::InvalidSensorId));
        }
        assert_eq!(decode_sensor_id(0, 0x758, &frame(1, 1)),
            Err(ProtocolError::InvalidSlot));
        assert_eq!(decode_sensor_id(6, 0x758, &frame(1, 1)),
            Err(ProtocolError::InvalidSlot));
    }

    #[test]
    fn requires_complete_distinct_snapshot() {
        let ids: Vec<_> = (1..=4).map(|slot|
            decode_sensor_id(slot, 0x758, &frame(slot as u8, slot as u32)).unwrap()
        ).collect();
        assert_eq!(Snapshot::new(4, ids.clone()).unwrap().ids(), ids.as_slice());
        assert_eq!(Snapshot::new(5, ids.clone()), Err(ProtocolError::IncompleteSnapshot));
        assert_eq!(Snapshot::new(4, vec![ids[0]; 4]), Err(ProtocolError::DuplicateSensorId));
    }
}
