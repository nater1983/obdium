//! UDS read-data-by-identifier reply validation, with no transport I/O.

use super::{response::positive_response, ProtocolError};

/// Read data by identifier (0x22), matching both bytes of the DID.
pub fn read_data_identifier(payload: &[u8], identifier: u16)
    -> Result<&[u8], ProtocolError>
{
    positive_response(payload, 0x22, &identifier.to_be_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_complete_identifier_and_negative_service() {
        assert_eq!(read_data_identifier(&[0x62, 0x04, 0xfe, 0x66], 0x04fe), Ok(&[0x66][..]));
        for pdu in [&[0x62, 0x04][..], &[0x62, 0x05, 0xfe, 0x66], &[0x62, 0x04, 0xff, 0x66],
            &[0x7f, 0x21, 0x31], &[0x7f, 0x22, 0x31, 0]] {
            assert_eq!(read_data_identifier(pdu, 0x04fe), Err(ProtocolError::UnexpectedResponse));
        }
        assert_eq!(read_data_identifier(&[0x7f, 0x22, 0x31], 0x04fe),
            Err(ProtocolError::NegativeResponse { service: 0x22, code: 0x31 }));
    }
}
