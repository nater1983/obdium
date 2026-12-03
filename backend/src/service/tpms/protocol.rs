//! TPMS domain errors and compatibility wrappers for the shared diagnostics layer.
//! Generic protocol decoding lives in crate::diagnostics.

use crate::diagnostics::{self, ProtocolError as SharedError};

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

impl From<SharedError> for ProtocolError {
    fn from(error: SharedError) -> Self {
        match error {
            SharedError::UnexpectedSender => Self::UnexpectedSender,
            SharedError::UnexpectedAddress => Self::UnexpectedAddress,
            SharedError::InvalidFrame => Self::InvalidFrame,
            SharedError::UnsupportedFrameType => Self::UnsupportedFrameType,
            SharedError::InvalidLength => Self::InvalidLength,
            SharedError::UnexpectedResponse => Self::UnexpectedResponse,
            SharedError::NegativeResponse { service, code } => Self::NegativeResponse { service, code },
        }
    }
}

/// Compatibility wrapper for existing TPMS callers.
pub fn single_frame(sender: u32, expected_sender: u32, address: u8, data: &[u8])
    -> Result<&[u8], ProtocolError>
{
    diagnostics::isotp::single_frame(sender, expected_sender, address, data).map_err(Into::into)
}

/// Compatibility wrapper for existing TPMS callers.
pub fn normal_single_frame(sender: u32, expected_sender: u32, data: &[u8])
    -> Result<&[u8], ProtocolError>
{
    diagnostics::isotp::normal_single_frame(sender, expected_sender, data).map_err(Into::into)
}

pub(crate) fn read_response<'a>(payload: &'a [u8], service: u8, identifier: u8)
    -> Result<&'a [u8], ProtocolError>
{
    diagnostics::response::positive_response(payload, service, &[identifier]).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrappers_preserve_domain_error_mapping() {
        assert_eq!(normal_single_frame(0x501, 0x500, &[1, 0x61]), Err(ProtocolError::UnexpectedSender));
        assert_eq!(single_frame(0x758, 0x758, 0x2a, &[0x2a, 4, 0x61]),
            Err(ProtocolError::InvalidLength));
        assert_eq!(read_response(&[0x7f, 0x21, 0x78], 0x21, 0x3b),
            Err(ProtocolError::NegativeResponse { service: 0x21, code: 0x78 }));
    }
}
