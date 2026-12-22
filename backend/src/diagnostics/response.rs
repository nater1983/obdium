//! Common diagnostic response envelope checks. No requests are dispatched.

use super::ProtocolError;

/// Match the requested service and echoed identifier bytes, or report
/// an exact negative response for that service. Callers validate data length.
pub(crate) fn positive_response<'a>(
    payload: &'a [u8],
    service: u8,
    identifier: &[u8],
) -> Result<&'a [u8], ProtocolError> {
    if payload.first() == Some(&0x7f) {
        return match payload {
            [0x7f, rejected, code] if *rejected == service =>
                Err(ProtocolError::NegativeResponse { service, code: *code }),
            _ => Err(ProtocolError::UnexpectedResponse),
        };
    }
    let positive = service.checked_add(0x40).ok_or(ProtocolError::UnexpectedResponse)?;
    match payload.split_first() {
        Some((&actual, data)) if actual == positive =>
            data.strip_prefix(identifier).ok_or(ProtocolError::UnexpectedResponse),
        _ => Err(ProtocolError::UnexpectedResponse),
    }
}
