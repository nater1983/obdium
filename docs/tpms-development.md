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
