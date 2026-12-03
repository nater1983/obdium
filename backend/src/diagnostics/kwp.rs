//! KWP2000 local identifier reply validation, with no transport I/O.

use super::{response::positive_response, ProtocolError};

/// Read data by local identifier (0x21). Returns only the data bytes.
pub fn read_local_identifier(payload: &[u8], identifier: u8)
    -> Result<&[u8], ProtocolError>
{
    positive_response(payload, 0x21, &[identifier])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_identifier_is_checked() {
        assert_eq!(read_local_identifier(&[0x61, 0x3b, 33, 32], 0x3b), Ok(&[33, 32][..]));
        assert_eq!(read_local_identifier(&[0x61, 0x20, 33], 0x3b),
            Err(ProtocolError::UnexpectedResponse));
        assert_eq!(read_local_identifier(&[0x7f, 0x21, 0x78], 0x3b),
            Err(ProtocolError::NegativeResponse { service: 0x21, code: 0x78 }));
    }
}
