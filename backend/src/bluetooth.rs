//! Bluetooth support for ELM327 adapters (Linux / BlueZ).
//!
//! Bluetooth Classic ELM327 adapters expose the Serial Port Profile (SPP),
//! which is a serial line carried over an RFCOMM channel. Instead of
//! needing `sudo rfcomm bind` to create a `/dev/rfcomm*` device, OBDium
//! opens an RFCOMM socket directly and wraps it in the same `SerialPort`
//! trait the rest of the code already uses.
//!
//! The adapter has to be paired once with the system first (for example with
//! `bluetoothctl`, PIN usually `1234` or `0000`). Paired adapters are listed
//! as ports named `BLUETOOTH <name> (<MAC>)`.

use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, StopBits};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::Command;
use std::time::Duration;

/// Port names starting with this are Bluetooth adapters, not serial devices.
pub const PORT_PREFIX: &str = "BLUETOOTH";

const AF_BLUETOOTH: libc::c_int = 31;
const BTPROTO_RFCOMM: libc::c_int = 3;
/// Serial Port Profile UUID.
const SPP_UUID: &str = "00001101-0000-1000-8000-00805f9b34fb";
/// Bluetooth is slower than a cable; never wait less than this for a byte.
const MIN_READ_TIMEOUT: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[repr(C)]
struct SockaddrRc {
    rc_family: libc::sa_family_t,
    rc_bdaddr: [u8; 6],
    rc_channel: u8,
}

#[derive(Debug, Clone)]
pub struct BluetoothAdapter {
    pub name: String,
    pub address: String,
}

impl BluetoothAdapter {
    pub fn port_name(&self) -> String {
        format!("{PORT_PREFIX} {} ({})", self.name, self.address)
    }
}

pub fn is_bluetooth_port(port: &str) -> bool {
    port.trim().to_ascii_uppercase().starts_with(PORT_PREFIX)
}

/// Pull the MAC address out of a port name like `BLUETOOTH OBDII (AA:BB:CC:DD:EE:FF)`.
/// A bare MAC after the prefix (`BLUETOOTH AA:BB:CC:DD:EE:FF`) also works.
pub fn address_from_port(port: &str) -> Option<String> {
    let port = port.trim();
    let candidate = match (port.rfind('('), port.rfind(')')) {
        (Some(open), Some(close)) if close > open => &port[open + 1..close],
        _ => port.rsplit(' ').next()?,
    };
    parse_mac(candidate).map(|_| candidate.to_ascii_uppercase())
}

fn parse_mac(mac: &str) -> Option<[u8; 6]> {
    let parts: Vec<&str> = mac.split(':').collect();
    if parts.len() != 6 {
        return None;
    }
    let mut out = [0u8; 6];
    for (i, part) in parts.iter().enumerate() {
        out[i] = u8::from_str_radix(part, 16).ok()?;
    }
    Some(out)
}

/// Does this paired device look like an OBD adapter?
fn looks_like_obd(name: &str, uuids: &[String]) -> bool {
    let has_spp = uuids.iter().any(|u| u.eq_ignore_ascii_case(SPP_UUID));
    let lname = name.to_ascii_lowercase();
    let obd_name = [
        "obd", "elm", "vlink", "v-link", "veepeak", "obdlink", "konnwei", "vgate", "icar",
        "carista", "scan", "kw90", "android-vlink",
    ]
    .iter()
    .any(|k| lname.contains(k));
    has_spp || obd_name
}

/// Split a `busctl introspect` value into tokens, keeping quoted strings whole.
fn busctl_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut tok = String::from("\"");
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(n) = chars.next() {
                            tok.push(n);
                        }
                    }
                    '"' => break,
                    _ => tok.push(c),
                }
            }
            out.push(tok);
        } else {
            let mut tok = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                tok.push(c);
                chars.next();
            }
            out.push(tok);
        }
    }
    out
}

/// Properties of one D-Bus interface, in the same `{name: {"type", "data"}}`
/// shape busctl's JSON uses. busctl's own JSON output can't be used: it fails
/// outright ("Failed to create new json object") once BlueZ has cached
/// devices with some advertising data.
fn interface_properties(path: &str, interface: &str) -> Option<serde_json::Value> {
    let out = Command::new("busctl")
        .args(["--system", "introspect", "org.bluez", path, interface])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut props = serde_json::Map::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let tokens = busctl_tokens(line);
        if tokens.len() < 4 || tokens[1] != "property" || !tokens[0].starts_with('.') {
            continue;
        }
        let name = tokens[0][1..].to_string();
        let sig = tokens[2].as_str();
        let vals = &tokens[3..];
        if vals.first().map(String::as_str) == Some("-") {
            continue; // not set
        }
        let unquote = |t: &String| t.strip_prefix('"').map(String::from);
        let data = match sig {
            "s" | "o" => vals.first().and_then(unquote).map(serde_json::Value::from),
            "b" => vals.first().map(|v| serde_json::Value::from(v == "true")),
            "n" | "q" | "i" | "u" | "y" | "x" | "t" => {
                vals.first().and_then(|v| v.parse::<i64>().ok()).map(serde_json::Value::from)
            }
            "as" => Some(serde_json::Value::from(
                vals.iter().skip(1).filter_map(unquote).collect::<Vec<_>>(),
            )),
            _ => None,
        };
        if let Some(data) = data {
            props.insert(name, serde_json::json!({ "type": sig, "data": data }));
        }
    }
    Some(serde_json::Value::Object(props))
}

/// The Bluetooth adapter(s) and devices BlueZ knows about.
fn managed_objects() -> Option<serde_json::Map<String, serde_json::Value>> {
    let out = match Command::new("busctl")
        .args(["--system", "tree", "--list", "org.bluez"])
        .output()
    {
        Ok(o) if o.status.success() => o.stdout,
        Ok(o) => {
            println!(
                "bluetooth: could not query BlueZ: {}",
                String::from_utf8_lossy(&o.stderr).trim()
            );
            return None;
        }
        Err(err) => {
            println!("bluetooth: busctl not available: {err}");
            return None;
        }
    };

    let adapter_re = regex::Regex::new(r"^/org/bluez/hci\d+$").unwrap();
    let device_re = regex::Regex::new(r"^/org/bluez/hci\d+/dev_[0-9A-Fa-f_]{17}$").unwrap();
    let mut objects = serde_json::Map::new();
    for path in String::from_utf8_lossy(&out).lines().map(str::trim) {
        let interface = if adapter_re.is_match(path) {
            "org.bluez.Adapter1"
        } else if device_re.is_match(path) {
            "org.bluez.Device1"
        } else {
            continue;
        };
        if let Some(props) = interface_properties(path, interface) {
            objects.insert(path.to_string(), serde_json::json!({ interface: props }));
        }
    }
    Some(objects)
}

/// A Bluetooth device as shown in OBDium's Bluetooth panel.
#[derive(Debug, Clone, serde::Serialize)]
pub struct BtDevice {
    pub name: String,
    pub address: String,
    pub paired: bool,
    pub connected: bool,
    /// Bluetooth Classic (has a device class). Low-energy-only devices can't
    /// carry the serial profile ELM327 adapters use.
    pub classic: bool,
    /// Name or profile says it is probably an OBD adapter.
    pub likely_obd: bool,
    pub rssi: Option<i64>,
    /// The name OBDium's port list uses for it.
    pub port: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct BtStatus {
    /// The laptop has a Bluetooth radio and BlueZ is running.
    pub available: bool,
    pub powered: bool,
    pub adapter_path: String,
    /// Known devices (paired, or seen in a recent search), OBD-like first.
    pub devices: Vec<BtDevice>,
}

fn adapter_path(objects: &serde_json::Map<String, serde_json::Value>) -> Option<(String, bool)> {
    objects.iter().find_map(|(path, ifs)| {
        let a = &ifs["org.bluez.Adapter1"];
        if a.is_null() {
            None
        } else {
            Some((path.clone(), a["Powered"]["data"].as_bool().unwrap_or(false)))
        }
    })
}

fn devices_from(objects: &serde_json::Map<String, serde_json::Value>) -> Vec<BtDevice> {
    let mut devices = Vec::new();
    for interfaces in objects.values() {
        let device = &interfaces["org.bluez.Device1"];
        if device.is_null() {
            continue;
        }
        let Some(address) = device["Address"]["data"].as_str() else {
            continue;
        };
        let address = address.to_ascii_uppercase();
        let raw_name = device["Name"]["data"].as_str();
        let mut name = device["Alias"]["data"]
            .as_str()
            .or(raw_name)
            .unwrap_or("")
            .replace(['(', ')'], "")
            .trim()
            .to_string();
        // BlueZ uses the address as the alias of devices with no name
        if raw_name.is_none() && name.eq_ignore_ascii_case(&address.replace(':', "-")) {
            name.clear();
        }
        let uuids: Vec<String> = device["UUIDs"]["data"]
            .as_array()
            .map(|a| a.iter().filter_map(|u| u.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let has_spp = uuids.iter().any(|u| u.eq_ignore_ascii_case(SPP_UUID));
        let classic = !device["Class"].is_null() || has_spp;
        let named = if name.is_empty() { "Unnamed device".to_string() } else { name.clone() };
        let likely_obd = !name.is_empty() && looks_like_obd(&name, &uuids) || has_spp;
        let adapter = BluetoothAdapter { name: named.clone(), address: address.clone() };
        devices.push(BtDevice {
            name: named,
            port: adapter.port_name(),
            address,
            paired: device["Paired"]["data"].as_bool().unwrap_or(false),
            connected: device["Connected"]["data"].as_bool().unwrap_or(false),
            classic,
            likely_obd,
            rssi: device["RSSI"]["data"].as_i64(),
        });
    }
    // OBD-looking first, then paired, then strongest signal
    devices.sort_by(|a, b| {
        b.likely_obd
            .cmp(&a.likely_obd)
            .then(b.paired.cmp(&a.paired))
            .then(b.rssi.unwrap_or(-200).cmp(&a.rssi.unwrap_or(-200)))
    });
    devices
}

/// State of the laptop's Bluetooth and the devices BlueZ knows about.
pub fn status() -> BtStatus {
    let Some(objects) = managed_objects() else {
        return BtStatus { available: false, powered: false, adapter_path: String::new(), devices: Vec::new() };
    };
    let Some((path, powered)) = adapter_path(&objects) else {
        return BtStatus { available: false, powered: false, adapter_path: String::new(), devices: Vec::new() };
    };
    BtStatus { available: true, powered, adapter_path: path, devices: devices_from(&objects) }
}

/// Turn the laptop's Bluetooth radio on or off.
pub fn set_powered(on: bool) -> Result<(), String> {
    let st = status();
    if !st.available {
        return Err("This computer has no Bluetooth adapter, or the Bluetooth service is not running.".into());
    }
    let out = Command::new("busctl")
        .args([
            "--system", "set-property", "org.bluez", &st.adapter_path, "org.bluez.Adapter1",
            "Powered", "b", if on { "true" } else { "false" },
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.contains("Blocked") || err.contains("rfkill") {
            Err("Bluetooth is switched off by a hardware or rfkill switch.".into())
        } else {
            Err(err)
        }
    }
}

/// Paired Bluetooth devices that look like OBD adapters, read from BlueZ over D-Bus.
pub fn paired_adapters() -> Vec<BluetoothAdapter> {
    let Some(objects) = managed_objects() else {
        return Vec::new();
    };
    devices_from(&objects)
        .into_iter()
        .filter(|d| d.paired && d.likely_obd)
        .map(|d| BluetoothAdapter { name: d.name, address: d.address })
        .collect()
}

/// One long-lived `bluetoothctl` in a pseudo-terminal. Discovery only runs
/// while the D-Bus client that started it is alive, and pairing prompts
/// ("Enter PIN code:") don't end in a newline, so a pty is needed to see and
/// answer them. The session's own agent answers prompts for pairings it
/// starts, so the system's default agent is left alone.
struct BtShell {
    master: std::fs::File,
    child: std::process::Child,
    rx: std::sync::mpsc::Receiver<String>,
}

impl BtShell {
    fn start() -> Result<Self, String> {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if rc != 0 {
            return Err(format!("could not open a pseudo-terminal: {}", last_error()));
        }
        let master = unsafe { std::fs::File::from_raw_fd(master) };
        let slave = unsafe { OwnedFd::from_raw_fd(slave) };

        let dup = |fd: &OwnedFd| fd.try_clone().map_err(|e| e.to_string());
        let child = Command::new("bluetoothctl")
            .stdin(std::process::Stdio::from(dup(&slave)?))
            .stdout(std::process::Stdio::from(dup(&slave)?))
            .stderr(std::process::Stdio::from(slave))
            .spawn()
            .map_err(|e| format!("could not start bluetoothctl: {e}"))?;

        let (tx, rx) = std::sync::mpsc::channel();
        let mut reader = master.try_clone().map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            let ansi = regex::Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]|[\x01\x02\r]").unwrap();
            let mut buf = String::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = match reader.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buf.push_str(&ansi.replace_all(&String::from_utf8_lossy(&chunk[..n]), ""));
                while let Some(pos) = buf.find('\n') {
                    let line: String = buf.drain(..=pos).collect();
                    if tx.send(line.trim().to_string()).is_err() {
                        return;
                    }
                }
                // prompts that wait for an answer have no newline
                if buf.contains("PIN code") || buf.contains("passkey") || buf.contains("(yes/no)") {
                    if tx.send(std::mem::take(&mut buf).trim().to_string()).is_err() {
                        return;
                    }
                }
            }
        });

        let mut shell = BtShell { master, child, rx };
        // let it register its agent before we use it
        shell.wait_for(Duration::from_secs(3), |l| l.contains("Agent registered").then_some(()));
        Ok(shell)
    }

    fn send(&mut self, cmd: &str) {
        let _ = self.master.write_all(format!("{cmd}\n").as_bytes());
    }

    /// Feed lines to `f` until it returns Some or the time runs out.
    fn wait_for<T>(&mut self, timeout: Duration, mut f: impl FnMut(&str) -> Option<T>) -> Option<T> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                return None;
            }
            match self.rx.recv_timeout(left) {
                Ok(line) => {
                    if let Some(v) = f(&line) {
                        return Some(v);
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return None,
                Err(_) => return None,
            }
        }
    }
}

impl Drop for BtShell {
    fn drop(&mut self) {
        self.send("quit");
        for _ in 0..20 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Search for nearby devices for `secs` seconds. `progress` gets the device
/// list every time a new device turns up.
pub fn scan(secs: u64, mut progress: impl FnMut(&[BtDevice])) -> Result<Vec<BtDevice>, String> {
    let st = status();
    if !st.available {
        return Err("This computer has no Bluetooth adapter, or the Bluetooth service is not running.".into());
    }
    if !st.powered {
        return Err("Bluetooth is turned off. Turn it on first.".into());
    }

    let mut shell = BtShell::start()?;
    shell.send("scan on");
    let deadline = std::time::Instant::now() + Duration::from_secs(secs);
    let mut last_report = std::time::Instant::now();
    while std::time::Instant::now() < deadline {
        let new_device = shell
            .wait_for(Duration::from_millis(1500), |l| {
                (l.contains("[NEW] Device") || (l.contains("[CHG] Device") && l.contains("Name:"))).then_some(())
            })
            .is_some();
        if new_device || last_report.elapsed() > Duration::from_secs(3) {
            progress(&status().devices);
            last_report = std::time::Instant::now();
        }
    }
    shell.send("scan off");
    shell.wait_for(Duration::from_secs(2), |l| l.contains("Discovery stopped").then_some(()));
    let devices = status().devices;
    progress(&devices);
    Ok(devices)
}

/// Pair with (and trust) an adapter. Most ELM327 adapters use PIN 1234,
/// some 0000, a few 6789; newer ones need no PIN at all.
pub fn pair(address: &str) -> Result<(), String> {
    if parse_mac(address).is_none() {
        return Err("Not a Bluetooth address.".into());
    }
    let address = address.to_ascii_uppercase();
    const PINS: [&str; 3] = ["1234", "0000", "6789"];

    enum Step {
        Pin,
        Confirm,
        Done(Result<(), String>),
    }
    fn step(l: &str) -> Option<Step> {
        if l.contains("PIN code") {
            Some(Step::Pin)
        } else if l.contains("passkey") || l.contains("(yes/no)") {
            Some(Step::Confirm)
        } else if l.contains("Pairing successful") || l.contains("AlreadyExists") {
            Some(Step::Done(Ok(())))
        } else if l.contains("Failed to pair") || l.contains("not available") {
            Some(Step::Done(Err(l.to_string())))
        } else {
            None
        }
    }

    let mut shell = BtShell::start()?;
    let mut last_error = String::from("The adapter did not answer.");
    for pin in PINS {
        shell.send(&format!("pair {address}"));
        let mut outcome = None;
        // answer up to a couple of prompts, then take the outcome
        for _ in 0..3 {
            match shell.wait_for(Duration::from_secs(30), step) {
                Some(Step::Pin) => shell.send(pin),
                Some(Step::Confirm) => shell.send("yes"),
                Some(Step::Done(r)) => {
                    outcome = Some(r);
                    break;
                }
                None => break,
            }
        }

        match outcome {
            Some(Ok(())) => {
                shell.send(&format!("trust {address}"));
                shell.wait_for(Duration::from_secs(3), |l| l.contains("trust succeeded").then_some(()));
                return Ok(());
            }
            Some(Err(e)) if e.contains("AuthenticationFailed") || e.contains("AuthenticationRejected") => {
                // wrong PIN: try the next one
                last_error = format!("The adapter rejected the PINs tried ({}).", PINS.join(", "));
                continue;
            }
            Some(Err(e)) => {
                last_error = if e.contains("not available") {
                    "The adapter is not in range. Search first, with the adapter plugged in and the ignition on.".to_string()
                } else if e.contains("ConnectionAttemptFailed") || e.contains("Page Timeout") {
                    "The adapter did not answer. Is it plugged in and the ignition on?".to_string()
                } else {
                    format!("Pairing failed: {e}")
                };
                break;
            }
            None => {
                last_error = "The adapter did not answer within 30 seconds.".into();
                break;
            }
        }
    }
    Err(last_error)
}

/// Remove a pairing.
pub fn forget(address: &str) -> Result<(), String> {
    if parse_mac(address).is_none() {
        return Err("Not a Bluetooth address.".into());
    }
    let st = status();
    let path = format!("{}/dev_{}", st.adapter_path, address.to_ascii_uppercase().replace(':', "_"));
    let out = Command::new("busctl")
        .args(["--system", "call", "org.bluez", &st.adapter_path, "org.bluez.Adapter1", "RemoveDevice", "o", &path])
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Ask the adapter which RFCOMM channel its serial port is on.
/// Almost every ELM327 uses channel 1, which is the fallback.
fn spp_channel(address: &str) -> u8 {
    let output = Command::new("timeout")
        .args(["8", "sdptool", "search", "--bdaddr", address, "SP"])
        .output();
    if let Ok(o) = output {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            if let Some(rest) = line.trim().strip_prefix("Channel:") {
                if let Ok(ch) = rest.trim().parse::<u8>() {
                    return ch;
                }
            }
        }
    }
    1
}

fn last_error() -> io::Error {
    io::Error::last_os_error()
}

/// Wait until `fd` is readable/writable. Returns Ok(false) on timeout.
fn wait_for(fd: libc::c_int, events: libc::c_short, timeout: Duration) -> io::Result<bool> {
    let mut pfd = libc::pollfd { fd, events, revents: 0 };
    let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
    loop {
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        if rc < 0 {
            let err = last_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        return Ok(rc > 0);
    }
}

/// An ELM327 reached over a Bluetooth RFCOMM socket.
pub struct RfcommPort {
    fd: OwnedFd,
    name: String,
    timeout: Duration,
}

impl RfcommPort {
    /// Connect to the adapter named by `port` (see [`address_from_port`]).
    pub fn open(port: &str) -> io::Result<Self> {
        let address = address_from_port(port).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "no Bluetooth address in port name")
        })?;
        let channel = spp_channel(&address);
        println!("bluetooth: connecting to {address} on RFCOMM channel {channel}");
        let fd = Self::connect(&address, channel).map_err(|err| {
            let hint = match err.raw_os_error() {
                Some(libc::EHOSTDOWN) | Some(libc::EHOSTUNREACH) => {
                    "adapter is out of range or has no power (plug it in and turn the ignition on)"
                }
                Some(libc::ECONNREFUSED) => "adapter refused the connection (try pairing it again)",
                Some(libc::EACCES) | Some(libc::EPERM) => "permission denied by the Bluetooth service",
                _ => return err,
            };
            io::Error::new(err.kind(), format!("{hint} ({err})"))
        })?;
        Ok(Self {
            fd,
            name: port.trim().to_string(),
            timeout: MIN_READ_TIMEOUT,
        })
    }

    fn connect(address: &str, channel: u8) -> io::Result<OwnedFd> {
        let mac = parse_mac(address)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "bad Bluetooth address"))?;

        let raw = unsafe {
            libc::socket(
                AF_BLUETOOTH,
                libc::SOCK_STREAM | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC,
                BTPROTO_RFCOMM,
            )
        };
        if raw < 0 {
            return Err(last_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };

        // bdaddr_t is stored little-endian (reversed).
        let mut bdaddr = mac;
        bdaddr.reverse();
        let addr = SockaddrRc {
            rc_family: AF_BLUETOOTH as libc::sa_family_t,
            rc_bdaddr: bdaddr,
            rc_channel: channel,
        };

        let rc = unsafe {
            libc::connect(
                fd.as_raw_fd(),
                &addr as *const SockaddrRc as *const libc::sockaddr,
                std::mem::size_of::<SockaddrRc>() as libc::socklen_t,
            )
        };
        if rc < 0 {
            let err = last_error();
            if err.raw_os_error() != Some(libc::EINPROGRESS) {
                return Err(err);
            }
            if !wait_for(fd.as_raw_fd(), libc::POLLOUT, CONNECT_TIMEOUT)? {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "adapter did not answer (is it plugged in and the ignition on?)",
                ));
            }
            let mut so_error: libc::c_int = 0;
            let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
            let rc = unsafe {
                libc::getsockopt(
                    fd.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_ERROR,
                    &mut so_error as *mut libc::c_int as *mut libc::c_void,
                    &mut len,
                )
            };
            if rc < 0 {
                return Err(last_error());
            }
            if so_error != 0 {
                return Err(io::Error::from_raw_os_error(so_error));
            }
        }
        Ok(fd)
    }

    fn pending(&self) -> u32 {
        let mut n: libc::c_int = 0;
        let rc = unsafe { libc::ioctl(self.fd.as_raw_fd(), libc::FIONREAD, &mut n) };
        if rc < 0 {
            0
        } else {
            n.max(0) as u32
        }
    }

    fn io_to_serial(err: io::Error) -> serialport::Error {
        serialport::Error::new(serialport::ErrorKind::Io(err.kind()), err.to_string())
    }
}

impl Read for RfcommPort {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let fd = self.fd.as_raw_fd();
        if !wait_for(fd, libc::POLLIN, self.timeout)? {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
        }
        loop {
            let n = unsafe { libc::read(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            if n > 0 {
                return Ok(n as usize);
            }
            if n == 0 {
                // A closed socket would otherwise read as Ok(0) forever.
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "Bluetooth adapter disconnected",
                ));
            }
            let err = last_error();
            match err.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"))
                }
                _ => return Err(err),
            }
        }
    }
}

impl Write for RfcommPort {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let fd = self.fd.as_raw_fd();
        loop {
            if !wait_for(fd, libc::POLLOUT, self.timeout)? {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out"));
            }
            let n = unsafe {
                libc::send(
                    fd,
                    buf.as_ptr() as *const libc::c_void,
                    buf.len(),
                    libc::MSG_NOSIGNAL,
                )
            };
            if n >= 0 {
                return Ok(n as usize);
            }
            let err = last_error();
            match err.kind() {
                io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock => continue,
                _ => return Err(err),
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SerialPort for RfcommPort {
    fn name(&self) -> Option<String> {
        Some(self.name.clone())
    }
    // Baud rate has no meaning over Bluetooth.
    fn baud_rate(&self) -> serialport::Result<u32> {
        Ok(0)
    }
    fn data_bits(&self) -> serialport::Result<DataBits> {
        Ok(DataBits::Eight)
    }
    fn flow_control(&self) -> serialport::Result<FlowControl> {
        Ok(FlowControl::None)
    }
    fn parity(&self) -> serialport::Result<Parity> {
        Ok(Parity::None)
    }
    fn stop_bits(&self) -> serialport::Result<StopBits> {
        Ok(StopBits::One)
    }
    fn timeout(&self) -> Duration {
        self.timeout
    }
    fn set_baud_rate(&mut self, _baud_rate: u32) -> serialport::Result<()> {
        Ok(())
    }
    fn set_data_bits(&mut self, _data_bits: DataBits) -> serialport::Result<()> {
        Ok(())
    }
    fn set_flow_control(&mut self, _flow_control: FlowControl) -> serialport::Result<()> {
        Ok(())
    }
    fn set_parity(&mut self, _parity: Parity) -> serialport::Result<()> {
        Ok(())
    }
    fn set_stop_bits(&mut self, _stop_bits: StopBits) -> serialport::Result<()> {
        Ok(())
    }
    fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()> {
        self.timeout = timeout.max(MIN_READ_TIMEOUT);
        Ok(())
    }
    fn write_request_to_send(&mut self, _level: bool) -> serialport::Result<()> {
        Ok(())
    }
    fn write_data_terminal_ready(&mut self, _level: bool) -> serialport::Result<()> {
        Ok(())
    }
    fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
        Ok(true)
    }
    fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
        Ok(true)
    }
    fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
        Ok(false)
    }
    fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
        Ok(true)
    }
    fn bytes_to_read(&self) -> serialport::Result<u32> {
        Ok(self.pending())
    }
    fn bytes_to_write(&self) -> serialport::Result<u32> {
        Ok(0)
    }
    /// Discards bytes that have already arrived, like clearing a serial input buffer.
    fn clear(&self, buffer: ClearBuffer) -> serialport::Result<()> {
        if matches!(buffer, ClearBuffer::Output) {
            return Ok(());
        }
        let mut scratch = [0u8; 256];
        loop {
            let n = unsafe {
                libc::recv(
                    self.fd.as_raw_fd(),
                    scratch.as_mut_ptr() as *mut libc::c_void,
                    scratch.len(),
                    libc::MSG_DONTWAIT,
                )
            };
            if n > 0 {
                continue;
            }
            if n == 0 {
                return Err(serialport::Error::new(
                    serialport::ErrorKind::NoDevice,
                    "Bluetooth adapter disconnected",
                ));
            }
            let err = last_error();
            return match err.kind() {
                io::ErrorKind::WouldBlock => Ok(()),
                io::ErrorKind::Interrupted => continue,
                _ => Err(Self::io_to_serial(err)),
            };
        }
    }
    fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
        let fd = self.fd.try_clone().map_err(Self::io_to_serial)?;
        Ok(Box::new(RfcommPort {
            fd,
            name: self.name.clone(),
            timeout: self.timeout,
        }))
    }
    fn set_break(&self) -> serialport::Result<()> {
        Ok(())
    }
    fn clear_break(&self) -> serialport::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_port_names() {
        assert_eq!(
            address_from_port("BLUETOOTH OBDII (aa:bb:cc:dd:ee:0f)").as_deref(),
            Some("AA:BB:CC:DD:EE:0F")
        );
        assert_eq!(
            address_from_port("BLUETOOTH 00:1D:A5:68:98:8A").as_deref(),
            Some("00:1D:A5:68:98:8A")
        );
        assert_eq!(address_from_port("BLUETOOTH OBDII"), None);
        assert!(is_bluetooth_port("Bluetooth OBDII (00:1D:A5:68:98:8A)"));
        assert!(!is_bluetooth_port("/dev/ttyUSB0"));
    }

    #[test]
    fn filters_devices() {
        assert!(looks_like_obd("OBDII", &[]));
        assert!(looks_like_obd("Gadget", &[SPP_UUID.to_string()]));
        assert!(!looks_like_obd("iPhone (6)", &["0000110a-0000-1000-8000-00805f9b34fb".into()]));
    }

    #[test]
    fn tokenizes_busctl_values() {
        let t = busctl_tokens(r#".UUIDs property as 2 "0000110a-x" "a \"q\" b" emits-change"#);
        assert_eq!(t[3], "2");
        assert_eq!(t[4], "\"0000110a-x");
        assert_eq!(t[5], "\"a \"q\" b");
        assert_eq!(t[6], "emits-change");
    }

    #[test]
    fn sockaddr_layout() {
        assert_eq!(std::mem::size_of::<SockaddrRc>(), 10);
    }
}
