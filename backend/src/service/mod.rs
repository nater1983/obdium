//! Manufacturer-specific service functions, separate from generic OBD-II PIDs.
//! Vehicle identification alone must not authorize diagnostic writes.

pub mod tpms;
pub mod throttle;
