#[cfg(target_os = "linux")]
pub mod bluetooth;

mod cmd;
pub mod ai_providers;
pub mod diagnostics;
pub mod dicts;
pub mod explain;
pub mod mcp;
pub mod mid;
pub mod obd;
mod pid;
mod replay;
mod response;
pub mod scalar;
pub mod service;
pub mod vin;

use std::sync::atomic::AtomicUsize;

pub use cmd::*;
pub use obd::*;
pub use pid::*;
pub use response::*;

// Slackware installs read-only application data under /usr/share/obdium.
#[cfg(target_os = "linux")]
const CODE_DESC_DB_PATH: &str = "/usr/share/obdium/data/code-descriptions.sqlite";
#[cfg(target_os = "linux")]
const MODE22_PIDS_DB_PATH: &str = "/usr/share/obdium/data/model-pids.sqlite";

#[cfg(not(target_os = "linux"))]
const CODE_DESC_DB_PATH: &str = "./data/code-descriptions.sqlite";
#[cfg(not(target_os = "linux"))]
const MODE22_PIDS_DB_PATH: &str = "./data/model-pids.sqlite";

/// Whether or not to pause OBD threads
/// Keeps track of how many threads want to pause obd
/// If > 0, do not do low priority actions
pub static PAUSE_OBD_COUNT: AtomicUsize = AtomicUsize::new(0);
