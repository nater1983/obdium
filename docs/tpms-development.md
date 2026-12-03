# OBD-only TPMS service functions

## Phase 1: research and capability framework

Initial research target: 2014 Jeep Compass, Wireless Control Module (WCM).
The service information describes WCM data display and TPMS programming
functions, but does not establish the actual diagnostic request bytes,
response identifiers, or ELM327 accessibility for the target vehicle.
Candidate identification is not module detection. No transport operations
are implemented in this phase.

The framework consumes decoded make, model and year, without modifying the
VIN decoder. If the VIN decoder provides an incorrect make, eligibility
fails closed. No RF hardware, sensor activation, cloning or blank-sensor
programming is in scope.

## Transport work required before enabling any reads

- Establish the exact WCM network and diagnostic addressing from a verified
  vehicle-specific source or authorized diagnostic capture.
- Confirm adapter access to that network through the OBD connector.
- Use a documented read-only identification request and validate its
  responding ECU, service, payload and negative responses.
- Serialize adapter configuration and diagnostic transactions with ordinary
  PID polling, terminal commands and MCP requests. Do not hold the global
  connection registry lock during I/O.
- Restore original addressing, filtering, protocol and formatting before
  resuming ordinary polling. If restoration cannot be established,
  disconnect safely and report the failure.
- Keep replay/demo mode separate from live vehicle operations.
- Use bounded timeouts and test malformed, partial and unexpected replies.

## State-changing operations

Clear codes, sensor registration and relearn remain disabled. Future
implementation requires documented procedures, verified module identity,
known sensor IDs when required, explicit user confirmation and read-back
verification. A positive response alone is not proof of relearn completion.
Never disable TPMS or suppress genuine low-pressure warnings.

## Validation

Run from backend:

    cargo test --lib service::tpms

This phase adds four unit tests for candidate identification and capability
gating. It does not claim hardware compatibility or successful relearning.

## Phase 2: offline Toyota reference codec

Reference: [roosht3/tpms-relearn protocol notes](https://github.com/roosht3/tpms-relearn/blob/d8c9741e9319d03403c02e66b789f9a0814f54ad/docs/protocol.md) and [service implementation](https://github.com/roosht3/tpms-relearn/blob/d8c9741e9319d03403c02e66b789f9a0814f54ad/tpms_relearn/service.py), MIT licensed. Rust implementation is written from the documented wire layout, with the reference's attribution and license retained below.

The reference reports successful legacy CAN ID registration on a 2023 C-HR and a 2022 Corolla. The Toyota candidate profiles and offline single-frame decoder recognize the observed sensor-count and sensor-ID response formats. The decoder validates sender, extended address, length, response identifier, negative responses, sensor count, and unique nonempty IDs. It deliberately rejects segmented frames, pending replies and unrecognized layouts. Sensor slots are not wheel positions. The five-sensor count fixture is synthetic; it is not a separate live validation result.

No commands are dispatched, no live transport is connected, no frontend feature is enabled, and no write payloads are implemented. The untested Toyota UDS variant is out of scope for now. Jeep WCM addressing remains unverified; never use the Toyota profile on Jeep. Next: verified exclusive adapter transport, strict reply collection, restoration of settings, then read-only live validation.

Reference license: see [third-party notice](tpms-reference-license.txt).

## Phase 3a: exclusive adapter inspection

The new library API uses the existing OBD mutex and a scoped polling pause. It only accepts ATI and ATDPN, rejects replay/recording, checks for pending serial input, bounds read/write loops using the serial timeout and a deadline, validates a complete prompt-terminated response, restores the host serial timeout and disconnects on an uncertain exchange. It has no frontend/MCP handler. Busy access fails immediately rather than queuing. Five additional offline tests cover the pause guard, contention, demo/disconnected rejection, bounded response parsing, and adapter identification.

This is not live module detection. The ordinary terminal can change ELM configuration without tracking it; therefore CAN addressing changes and automatic restoration of the full adapter state are not yet implemented. No new ECU requests or write routines are enabled. Existing connection lifecycle and ordinary polling code remain unchanged. Timing and serial driver behavior still require live testing.
