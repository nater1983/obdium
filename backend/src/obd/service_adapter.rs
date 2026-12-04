//! Read-only service access to the existing adapter.

use super::OBD;
use crate::diagnostics::transport::{inspect_port, AdapterIdentity, TransportError};

impl OBD {
    pub(crate) fn inspect_throttle_pcm(&mut self) -> Result<crate::service::throttle::identity::Report, String> {
        if self.replay_requests || self.record_requests || self.freeze_frame_query {
            return Err("PCM scan unavailable during replay, recording or freeze-frame queries".into());
        }
        let result = match self.connection.as_mut() {
            Some(port) => crate::diagnostics::transport::throttle::inspect_port(port.as_mut()),
            None => return Err("No active adapter connection".into()),
        };
        if result.reconnect_required { self.disconnect(); }
        Ok(result)
    }
}

impl OBD {
    pub(crate) fn scan_throttle_adapter(&mut self) -> Result<crate::service::throttle::live::Snapshot, String> {
        if self.replay_requests || self.record_requests || self.freeze_frame_query {
            return Err("Throttle scan unavailable during replay, recording or freeze-frame queries".into());
        }
        let result = match self.connection.as_mut() {
            Some(port) => crate::diagnostics::transport::throttle_port(port.as_mut()),
            None => return Err("No active adapter connection".into()),
        };
        // Late or malformed replies must not contaminate dashboard polling.
        if result.is_err() { self.disconnect(); }
        result
    }
}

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

impl OBD {
    pub(crate) fn probe_compass_adapter(&mut self, kind: crate::diagnostics::transport::probe::ProbeKind) -> Result<crate::diagnostics::transport::probe::ProbeTrace, TransportError> {
        if self.replay_requests || self.record_requests {
            return Err(TransportError::ReplayOrRecording);
        }
        let result = match self.connection.as_mut() {
            Some(port) => crate::diagnostics::transport::probe::probe_port(port.as_mut(), kind),
            None => return Err(TransportError::NoConnection),
        };
        // Never resume standard PID traffic with altered settings.
        self.disconnect();
        result
    }
}


impl OBD {
    /// Bounded ATI terminal command without PID parsing. Uncertain exchanges
    /// disconnect instead of resuming polling on an unsynchronized stream.
    pub fn identify_adapter_terminal(&mut self) -> Result<String, String> {
        if self.replay_requests || self.record_requests {
            return Err("ATI unavailable during replay or recording".into());
        }
        let result = match self.connection.as_mut() {
            Some(port) => crate::diagnostics::transport::identify_port(port.as_mut()),
            None => return Err("No connection".into()),
        };
        if result.is_err() { self.disconnect(); }
        result.map_err(|err| format!("{err:?}"))
    }
}


impl OBD {
    pub(crate) fn scan_tpms_adapter(&mut self) -> Result<crate::diagnostics::transport::probe::ProbeTrace, String> {
        if self.replay_requests || self.record_requests {
            return Err("Live TPMS scan unavailable during recording or replay".into());
        }
        if self.tpms_target != Some(crate::service::tpms::TpmsTarget::JeepCompass2014Wcm) {
            return Err("No live TPMS route for the decoded vehicle (currently 2014 Compass candidate only)".into());
        }
        let result = match self.connection.as_mut() {
            Some(port) => crate::diagnostics::transport::probe::scan_port(port.as_mut()),
            None => return Err("No active adapter connection".into()),
        };
        if result.as_ref().map_or(true, |trace| trace.reconnect_required) { self.disconnect(); }
        result.map_err(|err| format!("{err:?}"))
    }
}
