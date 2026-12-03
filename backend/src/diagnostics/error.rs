//! Shared enhanced diagnostic protocol errors.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolError {
    UnexpectedSender,
    UnexpectedAddress,
    InvalidFrame,
    UnsupportedFrameType,
    InvalidLength,
    UnexpectedResponse,
    NegativeResponse { service: u8, code: u8 },
}
