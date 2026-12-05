//! Linux J2534 support. Discovery does not execute libraries.
pub mod probe;
mod discovery;
pub use discovery::{discover, Driver};

/// Do not send ELM AT commands to known OpenPort 2.0 serial interfaces.
pub fn is_openport_serial(path: &str) -> bool {
    let Ok(target) = std::fs::canonicalize(path) else { return false };
    if let Ok(entries) = std::fs::read_dir("/dev/serial/by-id") {
        if entries.flatten().any(|e| {
            e.file_name().to_string_lossy().starts_with("usb-Tactrix_OpenPort_2.0_")
                && std::fs::canonicalize(e.path()).ok().as_ref() == Some(&target)
        }) { return true; }
    }
    let Some(name) = target.file_name() else { return false };
    let Ok(device) = std::fs::canonicalize(std::path::Path::new("/sys/class/tty").join(name).join("device")) else { return false };
    device.ancestors().any(|p| {
        let vendor = std::fs::read_to_string(p.join("idVendor")).unwrap_or_default();
        let product = std::fs::read_to_string(p.join("idProduct")).unwrap_or_default();
        vendor.trim().eq_ignore_ascii_case("0403") && product.trim().eq_ignore_ascii_case("cc4d")
    })
}
