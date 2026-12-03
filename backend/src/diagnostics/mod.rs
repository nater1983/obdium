//! Shared enhanced diagnostic building blocks, independent of service profiles.
//! No additional ECU requests or service operations are enabled here.

mod error;
pub mod isotp;
pub mod kwp;
pub(crate) mod response;
pub mod transport;
pub mod uds;

pub use error::ProtocolError;
