//! Native Linux J2534 v04.04 loader and bounded device/CAN probe.
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

// glibc dynamic loader. J2534's Windows unsigned long is always u32,
// including on 64-bit Linux.
#[link(name = "dl")]
extern "C" {
    fn dlopen(path: *const c_char, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> i32;
    fn dlerror() -> *const c_char;
}

const RTLD_NOW: i32 = 2;
const READ_VBATT: u32 = 3;
const CAN: u32 = 5;
const PASS_FILTER: u32 = 1;
const ERR_TIMEOUT: i32 = 9;
const ERR_BUFFER_EMPTY: i32 = 16;
pub const DEFAULT_CAN_WAIT: u64 = 30;
pub const MAX_WAIT: u64 = 300;

#[repr(C)]
#[derive(Clone, Copy)]
struct PassThruMsg {
    protocol_id: u32,
    rx_status: u32,
    tx_flags: u32,
    timestamp: u32,
    data_size: u32,
    extra_data_index: u32,
    data: [u8; 4128],
}
impl PassThruMsg {
    fn empty() -> Self {
        Self { protocol_id: CAN, rx_status: 0, tx_flags: 0, timestamp: 0,
            data_size: 0, extra_data_index: 0, data: [0; 4128] }
    }
    fn frame(&self) -> Option<(u32, &[u8])> {
        let n = self.data_size as usize;
        if self.protocol_id != CAN || !(4..=12).contains(&n)
            || self.rx_status & 0x03 != 0 {
            return None;
        }
        let id = u32::from_be_bytes(self.data[..4].try_into().ok()?);
        if id > 0x1fff_ffff || (self.rx_status & 0x100 == 0 && id > 0x7ff) {
            return None;
        }
        Some((id, &self.data[4..n]))
    }
}
const _: [(); 4152] = [(); std::mem::size_of::<PassThruMsg>()];
const _: [(); 4] = [(); std::mem::align_of::<PassThruMsg>()];

type Connect = unsafe extern "C" fn(u32, u32, u32, u32, *mut u32) -> i32;
type Disconnect = unsafe extern "C" fn(u32) -> i32;
type WriteMsgs = unsafe extern "C" fn(u32, *const PassThruMsg, *mut u32, u32) -> i32;
type ReadMsgs = unsafe extern "C" fn(u32, *mut PassThruMsg, *mut u32, u32) -> i32;
type StartFilter = unsafe extern "C" fn(u32, u32, *const PassThruMsg,
    *const PassThruMsg, *const PassThruMsg, *mut u32) -> i32;
type StopFilter = unsafe extern "C" fn(u32, u32) -> i32;
type Open = unsafe extern "C" fn(*const c_void, *mut u32) -> i32;
type Close = unsafe extern "C" fn(u32) -> i32;
type Version = unsafe extern "C" fn(u32, *mut c_char, *mut c_char, *mut c_char) -> i32;
type Ioctl = unsafe extern "C" fn(u32, u32, *const c_void, *mut c_void) -> i32;
type LastError = unsafe extern "C" fn(*mut c_char) -> i32;

fn loader_error() -> String {
    let p = unsafe { dlerror() };
    if p.is_null() {
        "unknown loader error".into()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

struct Library(*mut c_void);
impl Library {
    fn load(path: &Path) -> Result<Self, String> {
        if !path.is_absolute() {
            return Err("use an absolute path to a trusted J2534 library".into());
        }
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let handle = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            Err(loader_error())
        } else {
            Ok(Self(handle))
        }
    }
    fn symbol(&self, name: &str) -> Result<*mut c_void, String> {
        let c = CString::new(name).map_err(|e| e.to_string())?;
        unsafe { dlerror(); }
        let p = unsafe { dlsym(self.0, c.as_ptr()) };
        if p.is_null() {
            Err(format!("{name}: {}", loader_error()))
        } else {
            Ok(p)
        }
    }
}
impl Drop for Library {
    fn drop(&mut self) {
        unsafe { dlclose(self.0); }
    }
}

fn string(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

struct Api {
    open: Open,
    close: Close,
    version: Version,
    ioctl: Ioctl,
    last_error: LastError,
    connect: Connect,
    disconnect: Disconnect,
    read_msgs: ReadMsgs,
    write_msgs: WriteMsgs,
    start_filter: StartFilter,
    stop_filter: StopFilter,
    _library: Library,
}
impl Api {
    fn load(path: &Path, log: &mut dyn FnMut(String)) -> Result<Self, String> {
        let library = Library::load(path)?;
        // Resolve all v04.04 entry points before touching hardware.
        for name in [
            "PassThruOpen", "PassThruClose", "PassThruConnect",
            "PassThruDisconnect", "PassThruReadMsgs", "PassThruWriteMsgs",
            "PassThruStartPeriodicMsg", "PassThruStopPeriodicMsg",
            "PassThruStartMsgFilter", "PassThruStopMsgFilter",
            "PassThruSetProgrammingVoltage", "PassThruReadVersion",
            "PassThruGetLastError", "PassThruIoctl",
        ] {
            library.symbol(name)?;
            log(format!("PASS: {name}"));
        }
        // SAFETY: trusted library must implement the documented v04.04 C ABI.
        Ok(Self {
            open: unsafe { std::mem::transmute::<*mut c_void, Open>(library.symbol("PassThruOpen")?) },
            close: unsafe { std::mem::transmute::<*mut c_void, Close>(library.symbol("PassThruClose")?) },
            version: unsafe { std::mem::transmute::<*mut c_void, Version>(library.symbol("PassThruReadVersion")?) },
            ioctl: unsafe { std::mem::transmute::<*mut c_void, Ioctl>(library.symbol("PassThruIoctl")?) },
            last_error: unsafe { std::mem::transmute::<*mut c_void, LastError>(library.symbol("PassThruGetLastError")?) },
            connect: unsafe { std::mem::transmute::<*mut c_void, Connect>(library.symbol("PassThruConnect")?) },
            disconnect: unsafe { std::mem::transmute::<*mut c_void, Disconnect>(library.symbol("PassThruDisconnect")?) },
            read_msgs: unsafe { std::mem::transmute::<*mut c_void, ReadMsgs>(library.symbol("PassThruReadMsgs")?) },
            write_msgs: unsafe { std::mem::transmute::<*mut c_void, WriteMsgs>(library.symbol("PassThruWriteMsgs")?) },
            start_filter: unsafe { std::mem::transmute::<*mut c_void, StartFilter>(library.symbol("PassThruStartMsgFilter")?) },
            stop_filter: unsafe { std::mem::transmute::<*mut c_void, StopFilter>(library.symbol("PassThruStopMsgFilter")?) },
            _library: library,
        })
    }
    fn check(&self, operation: &str, rc: i32) -> Result<(), String> {
        if rc == 0 {
            return Ok(());
        }
        let mut buf = [0 as c_char; 80];
        let error_rc = unsafe { (self.last_error)(buf.as_mut_ptr()) };
        let detail = if error_rc == 0 { string(&buf) } else { format!("GetLastError rc={error_rc}") };
        Err(format!("{operation}: rc={rc} ({detail})"))
    }
    fn open(&self) -> Result<Device<'_>, String> {
        let mut id = 0;
        self.check("PassThruOpen", unsafe { (self.open)(ptr::null(), &mut id) })?;
        Ok(Device { api: self, id, closed: false })
    }
}

struct Device<'a> {
    api: &'a Api,
    id: u32,
    closed: bool,
}
impl Device<'_> {
    fn inspect(&self, log: &mut dyn FnMut(String)) -> Result<(), String> {
        let mut fw = [0 as c_char; 80];
        let mut dll = [0 as c_char; 80];
        let mut api = [0 as c_char; 80];
        self.api.check("PassThruReadVersion", unsafe {
            (self.api.version)(self.id, fw.as_mut_ptr(), dll.as_mut_ptr(), api.as_mut_ptr())
        })?;
        log(format!("firmware={} dll={} api={}", string(&fw), string(&dll), string(&api)));
        // OpenPort's documented smoke test accepts channel 0 for READ_VBATT.
        // Other vendors may require a connected channel; no channel is opened here.
        let mut mv: u32 = 0;
        self.api.check("READ_VBATT", unsafe {
            (self.api.ioctl)(0, READ_VBATT, ptr::null(), (&mut mv as *mut u32).cast())
        })?;
        log(format!("Battery voltage: {mv} mV"));
        Ok(())
    }
    fn receive_can(&self, baud: u32, obd_check: bool, wait_seconds: u64, log: &mut dyn FnMut(String)) -> Result<(), String> {
        let mut id = 0;
        self.api.check("PassThruConnect", unsafe {
            (self.api.connect)(self.id, CAN, 0, baud, &mut id)
        })?;
        log(format!("CAN channel {id} opened at {baud} bit/s"));
        let mut channel = Channel { device: self, id, filter: None, closed: false };
        let result = channel.receive(obd_check, wait_seconds, log);
        let cleanup = channel.close(log);
        result.and(cleanup)
    }
    fn close(mut self) -> Result<(), String> {
        self.closed = true;
        self.api.check("PassThruClose", unsafe { (self.api.close)(self.id) })
    }
}
impl Drop for Device<'_> {
    fn drop(&mut self) {
        if !self.closed {
            let rc = unsafe { (self.api.close)(self.id) };
            if rc != 0 {
                eprintln!("PassThruClose during cleanup: rc={rc}");
            }
        }
    }
}

struct Channel<'d, 'a> {
    device: &'d Device<'a>,
    id: u32,
    filter: Option<u32>,
    closed: bool,
}
impl Channel<'_, '_> {
    fn receive(&mut self, obd_check: bool, wait_seconds: u64, log: &mut dyn FnMut(String)) -> Result<(), String> {
        let api = self.device.api;
        let mut mask = PassThruMsg::empty();
        mask.data_size = 4;
        let mut pattern = mask;
        if obd_check {
            mask.data[..4].copy_from_slice(&0x7f8u32.to_be_bytes());
            pattern.data[..4].copy_from_slice(&0x7e8u32.to_be_bytes());
        }
        let mut filter = 0;
        api.check("PassThruStartMsgFilter", unsafe {
            (api.start_filter)(self.id, PASS_FILTER, &mask, &pattern, ptr::null(), &mut filter)
        })?;
        self.filter = Some(filter);
        log(format!("CAN receive filter {filter} installed"));
        if obd_check {
            // Standard SAE J1979 Mode 01 PID 00, single-frame functional request.
            // No arbitrary commands, actuator requests or programming operations.
            let mut request = PassThruMsg::empty();
            request.data_size = 12;
            request.data[..12].copy_from_slice(&[0, 0, 7, 0xdf, 2, 1, 0, 0, 0, 0, 0, 0]);
            let mut count = 1;
            api.check("PassThruWriteMsgs", unsafe {
                (api.write_msgs)(self.id, &request, &mut count, 250)
            })?;
            if count != 1 { return Err(format!("expected one transmitted message, driver reported {count}")); }
            log("TX 7DF 02 01 00 00 00 00 00 00 (supported PIDs)".into());
        }
        log(format!("Keeping CAN channel open for {wait_seconds} seconds; polling for messages"));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(wait_seconds);
        let mut received = 0u32;
        let mut ignored = 0u32;
        let mut printed = 0u32;
        let mut matched = 0u32;
        let mut reported_ecus = [false; 8];
        while std::time::Instant::now() < end {
            let mut messages = [PassThruMsg::empty(); 8];
            let mut count = messages.len() as u32;
            let rc = unsafe { (api.read_msgs)(self.id, messages.as_mut_ptr(), &mut count, 100) };
            if rc != 0 && rc != ERR_BUFFER_EMPTY && rc != ERR_TIMEOUT {
                return api.check("PassThruReadMsgs", rc);
            }
            if count as usize > messages.len() {
                return Err("driver returned an invalid message count".into());
            }
            if rc != 0 && count == 0 {
                std::thread::sleep(std::time::Duration::from_millis(5));
                continue;
            }
            for msg in &messages[..count as usize] {
                if let Some((id, data)) = msg.frame() {
                    received += 1;
                    if obd_check && msg.rx_status & 0x100 == 0 {
                        if let Some(bitmap) = supported_pid_bitmap(id, data) {
                            matched += 1;
                            let index = (id - 0x7e8) as usize;
                            if !reported_ecus[index] {
                                log(format!("ECU {id:03X}: 4100 supported PID bitmap {bitmap:08X}"));
                                reported_ecus[index] = true;
                            }
                        }
                    }
                    if printed < 32 {
                        let payload = data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
                        log(format!("RX id={id:03X} data={payload}"));
                        printed += 1;
                    }
                } else {
                    ignored += 1;
                }
            }
            if count == 0 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        log(format!("CAN receive summary: {received} valid frames, {ignored} ignored records"));
        if obd_check {
            log(format!("OBD-II response summary: {matched} matching positive responses"));
            if matched == 0 {
                return Err("No matching 41 00 response; check ignition, CAN configuration and driver RX trace".into());
            }
        }
        if received == 0 {
            return Err("no valid CAN frames received; bus may be idle or configuration incorrect".into());
        }
        Ok(())
    }
    fn close(mut self, log: &mut dyn FnMut(String)) -> Result<(), String> {
        let api = self.device.api;
        let filter_result = if let Some(filter) = self.filter.take() {
            api.check("PassThruStopMsgFilter", unsafe { (api.stop_filter)(self.id, filter) })
        } else { Ok(()) };
        let disconnect_result = api.check("PassThruDisconnect", unsafe { (api.disconnect)(self.id) });
        self.closed = true;
        if disconnect_result.is_ok() { log(format!("CAN channel closed")); }
        if let Err(ref e) = filter_result { log(e.clone()); }
        filter_result.and(disconnect_result)
    }
}
impl Drop for Channel<'_, '_> {
    fn drop(&mut self) {
        if !self.closed {
            let api = self.device.api;
            if let Some(filter) = self.filter.take() {
                unsafe { (api.stop_filter)(self.id, filter); }
            }
            unsafe { (api.disconnect)(self.id); }
        }
    }
}

fn supported_pid_bitmap(id: u32, data: &[u8]) -> Option<u32> {
    if !(0x7e8..=0x7ef).contains(&id) || data.len() < 7 || data[..3] != [6, 0x41, 0] {
        return None;
    }
    Some(u32::from_be_bytes(data[3..7].try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wait_bounds() {
        assert!(validate_wait(true, Some(500000), 1).is_ok());
        assert!(validate_wait(true, Some(500000), 300).is_ok());
        assert!(validate_wait(true, Some(500000), 0).is_err());
        assert!(validate_wait(true, None, 0).is_ok());
        assert!(validate_wait(true, None, 301).is_err());
        assert!(validate_wait(false, None, 1).is_err());
    }

    #[test]
    fn supported_pid_response_requires_correct_id_service_and_length() {
        let response = [6, 0x41, 0, 0xbe, 0x1f, 0xa8, 0x13, 0];
        assert_eq!(supported_pid_bitmap(0x7e8, &response), Some(0xbe1fa813));
        assert_eq!(supported_pid_bitmap(0x500, &response), None);
        assert_eq!(supported_pid_bitmap(0x7e8, &response[..6]), None);
        assert_eq!(supported_pid_bitmap(0x7e8, &[3, 0x7f, 1, 0x12]), None);
    }

    #[test]
    fn can_frame_layout_and_decode() {
        let mut msg = PassThruMsg::empty();
        msg.data_size = 7;
        msg.data[..7].copy_from_slice(&[0, 0, 7, 0xe8, 2, 0x41, 0x0c]);
        assert_eq!(msg.frame(), Some((0x7e8, &[2, 0x41, 0x0c][..])));
        assert_eq!(std::mem::size_of::<PassThruMsg>(), 4152);
        for size in [0, 3, 13, 4129, u32::MAX] {
            msg.data_size = size;
            assert!(msg.frame().is_none());
        }
        msg.data_size = 7;
        msg.rx_status = 1;
        assert!(msg.frame().is_none());
        msg.rx_status = 0;
        msg.data[..4].copy_from_slice(&0x800u32.to_be_bytes());
        assert!(msg.frame().is_none());
        msg.rx_status = 0x100;
        assert!(msg.frame().is_some());
    }
}


pub fn probe(path: &Path, open: bool, can_baud: Option<u32>, log: &mut dyn FnMut(String)) -> Result<(), String> {
    run_probe(path, open, can_baud, false, if can_baud.is_some() { DEFAULT_CAN_WAIT } else { 0 }, log)
}

/// Fixed, read-only OBD-II supported-PID request on 11-bit CAN at 500 kbit/s.
pub fn obd_check(path: &Path, log: &mut dyn FnMut(String)) -> Result<(), String> {
    run_probe(path, true, Some(500000), true, DEFAULT_CAN_WAIT, log)
}

/// Keep the device (and CAN filter/channel, if requested) open for a bounded period.
pub fn probe_with_wait(path: &Path, open: bool, can_baud: Option<u32>, obd_check: bool, wait_seconds: u64, log: &mut dyn FnMut(String)) -> Result<(), String> {
    if obd_check && (!open || can_baud != Some(500000)) {
        return Err("OBD check requires an open 500 kbit/s CAN channel".into());
    }
    run_probe(path, open, can_baud, obd_check, wait_seconds, log)
}

fn validate_wait(open: bool, can_baud: Option<u32>, wait_seconds: u64) -> Result<(), String> {
    if wait_seconds > MAX_WAIT || (can_baud.is_some() && wait_seconds == 0) || (!open && wait_seconds != 0) {
        return Err("wait must be 1–300 seconds for CAN, 0–300 seconds for device-only, or zero for symbol-only".into());
    }
    Ok(())
}

fn run_probe(path: &Path, open: bool, can_baud: Option<u32>, obd_check: bool, wait_seconds: u64, log: &mut dyn FnMut(String)) -> Result<(), String> {
    validate_wait(open, can_baud, wait_seconds)?;
    if let Some(baud) = can_baud {
        if !open || !matches!(baud, 125000 | 250000 | 500000 | 1000000) {
            return Err("invalid CAN probe configuration".into());
        }
    }
    let api = Api::load(path, log)?;
    log("J2534 library loaded".into());
    if open {
        let dev = api.open()?;
        log(format!("Opened device {}", dev.id));
        let result = dev.inspect(log).and_then(|_| {
            if let Some(baud) = can_baud {
                dev.receive_can(baud, obd_check, wait_seconds, log)
            } else {
                if wait_seconds > 0 {
                    log(format!("Keeping device open for {wait_seconds} seconds"));
                    std::thread::sleep(std::time::Duration::from_secs(wait_seconds));
                }
                Ok(())
            }
        });
        let closed = dev.close();
        match &closed {
            Ok(()) => log("Device closed".into()),
            Err(e) => log(e.clone()),
        }
        result.and(closed)?;
    }
    Ok(())
}
