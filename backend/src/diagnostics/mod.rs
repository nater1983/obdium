//! Shared enhanced diagnostic building blocks, independent of service profiles.
//! Also preserves the original public OBD-II diagnostics API.

mod error;
pub mod isotp;
pub mod kwp;
pub(crate) mod response;
pub mod transport;
pub mod uds;

pub use error::ProtocolError;

// Before this module existed, lib.rs exposed pid::diagnostics through its
// public glob re-export. Preserve that API when the explicit module shadows
// the glob, including existing MCP, explanation and frontend bridge callers.
pub use crate::pid::diagnostics::*;

#[cfg(test)]
mod compatibility_tests {
    #[test]
    fn legacy_diagnostics_types_remain_available() {
        fn same_type<T>(value: T) -> T { value }
        let legacy: Option<crate::pid::diagnostics::TroubleCode> = None;
        let _: Option<super::TroubleCode> = same_type(legacy);
        let _: Option<super::TroubleCodeCategory> = None::<crate::pid::diagnostics::TroubleCodeCategory>;
        let _: Option<super::FreezeFrame> = None::<crate::pid::diagnostics::FreezeFrame>;
        let _: Option<super::Test> = None::<crate::pid::diagnostics::Test>;
    }
}
