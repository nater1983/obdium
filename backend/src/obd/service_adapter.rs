//! Read-only service access to the existing adapter.

use super::OBD;
use crate::service::tpms::transport::{inspect_port, AdapterIdentity, TransportError};

impl OBD {
    pub(crate) fn inspect_service_adapter(&mut self) -> Result<AdapterIdentity, TransportError> {
        if self.replay_requests || self.record_requests {
            return Err(TransportError::ReplayOrRecording);
        }
        let result = match self.connection.as_mut() {
            Some(port) => inspect_port(port.as_mut()),
            None => return Err(TransportError::NoConnection),
        };
        if result.is_err() {
            // A failed exchange may leave a late response in the serial stream.
            self.disconnect();
        }
        result
    }
}
