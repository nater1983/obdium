use serde::{Deserialize, Serialize};
use sqlite::State;
use std::{default, fmt};

use crate::{
    engine::EngineType,
    scalar::{Scalar, Unit},
    Command, Error, Response, CODE_DESC_DB_PATH, OBD,
};

#[derive(Debug)]
pub enum OBDStandard {
    Standard(&'static str),
}

impl OBDStandard {
    pub fn from_u8(num: u8) -> Self {
        match num {
            1u8 => Self::Standard("OBD-II as defined by CARB"),
            2u8 => Self::Standard("OBD as defined by the EPA"),
            3u8 => Self::Standard("OBD and OBD-II"),
            4u8 => Self::Standard("OBD-I"),
            5u8 => Self::Standard("Not OBD compliant"),
            6u8 => Self::Standard("EOBD"),
            7u8 => Self::Standard("EOBD and OBD-II"),
            8u8 => Self::Standard("EOBD and OBD"),
            9u8 => Self::Standard("EOBD, OBD and OBD-II"),
            10u8 => Self::Standard("JOBD"),
            11u8 => Self::Standard("JOBD and OBD-II"),
            12u8 => Self::Standard("JOBD and EOBD"),
            13u8 => Self::Standard("JOBD, EOBD and OBD-II"),
            // 14-16: Reserved
            17u8 => Self::Standard("Engine Manufacturer Diagnostics"),
            18u8 => Self::Standard("Engine Manufacturer Diagnostics Enhanced"),
            19u8 => Self::Standard("Heavy Duty On-Board Diagnostics (Child/Partial)"),
            20u8 => Self::Standard("Heavy Duty On-Board Diagnostics"),
            21u8 => Self::Standard("World Wide Harmonized OBD"),
            // 22: Reserved
            23u8 => Self::Standard("Heavy Duty Euro OBD Stage I without NOx control"),
            24u8 => Self::Standard("Heavy Duty Euro OBD Stage I with NOx control"),
            25u8 => Self::Standard("Heavy Duty Euro OBD Stage II without NOx control"),
            26u8 => Self::Standard("Heavy Duty Euro OBD Stage II with NOx control"),
            // 27: Reserved
            28u8 => Self::Standard("Brazil OBD Phase 1"),
            29u8 => Self::Standard("Brazil OBD Phase 2"),
            30u8 => Self::Standard("Korean OBD"),
            31u8 => Self::Standard("India OBD I"),
            32u8 => Self::Standard("India OBD II"),
            33u8 => Self::Standard("Heavy Duty Euro OBD Stage VI"),
            // 34-250: Reserved
            // 251-255: Unavailable
            _ => Self::Standard("No data"),
        }
    }
}

impl fmt::Display for OBDStandard {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OBDStandard::Standard(value) => write!(f, "{}", value),
        }
    }
}

#[derive(Debug)]
pub enum AuxiliaryInputStatus {
    InUse,
    NotInUse,
}

impl AuxiliaryInputStatus {
    pub fn as_str(&self) -> &str {
        match self {
            AuxiliaryInputStatus::InUse => "Active",
            AuxiliaryInputStatus::NotInUse => "Inactive",
        }
    }
}

impl fmt::Display for AuxiliaryInputStatus {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum TroubleCodeCategory {
    Powertrain,
    Chassis,
    Body,
    Network,
    #[default]
    Unknown,
}

impl TroubleCodeCategory {
    pub fn system_letter(&self) -> char {
        match self {
            TroubleCodeCategory::Powertrain => 'P',
            TroubleCodeCategory::Chassis => 'C',
            TroubleCodeCategory::Body => 'B',
            TroubleCodeCategory::Network => 'U',
            TroubleCodeCategory::Unknown => '?',
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            TroubleCodeCategory::Powertrain => "Powertrain",
            TroubleCodeCategory::Chassis => "Chassis",
            TroubleCodeCategory::Body => "Body",
            TroubleCodeCategory::Network => "Network",
            TroubleCodeCategory::Unknown => "Unknown",
        }
    }
}

impl fmt::Display for TroubleCodeCategory {
    #[inline(always)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[derive(Debug, Default, Clone)]
pub struct TroubleCode {
    pub category: TroubleCodeCategory,
    pub dtc: String,
    pub description: String,

    /// Is this a permanant OBD code or a pending one ?
    pub permanant: bool,
}

impl TroubleCode {
    pub fn new(category: TroubleCodeCategory, dtc: String, permanant: bool) -> Self {
        let mut code = Self {
            category,
            dtc,
            description: String::default(),
            permanant,
        };

        code.set_description();
        code
    }

    pub fn set_description(&mut self) {
        self.description = "none".to_string(); // default

        // connect to trouble code data base
        let con = match sqlite::Connection::open(CODE_DESC_DB_PATH) {
            Ok(con) => con,
            Err(err) => {
                println!("when connecting to codes database: {err}");
                return;
            }
        };

        // query description for 'dtc'
        let query = "SELECT desc FROM codes WHERE id = ?";
        let mut statement = match con.prepare(query) {
            Ok(statement) => statement,
            Err(err) => {
                println!("when sanitizing statement {query}: {err}");
                return;
            }
        };

        match statement.bind((1, self.dtc.as_str())) {
            Ok(_) => {}
            Err(err) => {
                println!("when binding dtc '{}' to query {query}: {err}", self.dtc);
                return;
            }
        };

        if let Ok(State::Row) = statement.next() {
            self.description = statement.read::<String, _>("desc").unwrap_or_default();
        }
    }
}

impl fmt::Display for TroubleCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Showing details for trouble code {}:", self.dtc)?;
        writeln!(f, "Trouble code: {}", self.dtc)?;
        writeln!(f, "System letter: {}", self.category.system_letter())?;
        writeln!(f, "Location: {}", self.category)?;
        writeln!(f, "Description: {}", self.description)?;
        write!(f, "Overview: {} is an issue related to {}. This code is from the {} component of the vehicle.", self.dtc, self.description, self.category)
    }
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Test {
    pub name: &'static str,
    pub available: bool,
    pub complete: bool,
}

impl fmt::Display for Test {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Test name: {}", self.name).unwrap();
        writeln!(
            f,
            "Available: {}",
            if self.available { "Yes" } else { "No" }
        )
        .unwrap();
        write!(f, "Complete: {}", if self.complete { "Yes" } else { "No" })
    }
}

impl Test {
    pub fn new(name: &'static str, available: bool, complete: bool) -> Self {
        Self {
            name,
            available,
            complete,
        }
    }

    fn no_data() -> Self {
        Self {
            name: "Unknown",
            ..Default::default()
        }
    }
}

/// One reading in a freeze frame, ready to show: e.g. "Engine speed",
/// "2150 RPM".
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FreezeFrameReading {
    pub name: &'static str,
    pub value: String,
}

/// The snapshot the engine computer saved when a code was set (service 02,
/// frame 0): the conditions at the moment of the fault.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FreezeFrame {
    /// The code that caused the snapshot, e.g. "P0301"
    pub code: String,
    pub readings: Vec<FreezeFrameReading>,
}

/// One on-board monitoring test result returned by service 06.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Mode06TestResult {
    /// Responding ECU address as printed by the adapter (for example, "7E8").
    /// Empty when the adapter has CAN headers disabled.
    pub ecu: String,
    pub monitor_id: u8,
    pub test_id: u8,
    pub unit_and_scaling_id: u8,
    /// Original 16-bit values are retained even when the scaling ID is unknown.
    pub test_value_raw: u16,
    pub min_test_limit_raw: u16,
    pub max_test_limit_raw: u16,
    /// Standard-scaled values. None means the UASID is unknown or non-numeric.
    pub test_value: Option<f64>,
    pub min_test_limit: Option<f64>,
    pub max_test_limit: Option<f64>,
    pub unit: Option<&'static str>,
    /// None when the UASID cannot be interpreted safely.
    pub passed: Option<bool>,
}

/// What a freeze frame reading's bytes mean.
enum Reading {
    /// value = f(A, B), in `unit`, shown with `decimals`
    Number(fn(f32, f32) -> f32, Unit, usize),
    /// Fuel system status (PID 03): open or closed loop
    FuelSystem,
}

/// The readings shown from a freeze frame, in the order shown. Formulas per
/// SAE J1979 (the same as for live data, service 01).
const FREEZE_FRAME_PIDS: [(u8, &str, Reading); 19] = [
    (0x0C, "Engine speed", Reading::Number(|a, b| (256.0 * a + b) / 4.0, Unit::RPM, 0)),
    (0x0D, "Vehicle speed", Reading::Number(|a, _| a, Unit::KilometersPerHour, 0)),
    (0x04, "Engine load", Reading::Number(|a, _| a * 100.0 / 255.0, Unit::Percent, 0)),
    (0x05, "Coolant temperature", Reading::Number(|a, _| a - 40.0, Unit::Celsius, 0)),
    (0x03, "Fuel system", Reading::FuelSystem),
    (0x06, "Short-term fuel trim, bank 1", Reading::Number(|a, _| (a - 128.0) * 100.0 / 128.0, Unit::Percent, 1)),
    (0x07, "Long-term fuel trim, bank 1", Reading::Number(|a, _| (a - 128.0) * 100.0 / 128.0, Unit::Percent, 1)),
    (0x08, "Short-term fuel trim, bank 2", Reading::Number(|a, _| (a - 128.0) * 100.0 / 128.0, Unit::Percent, 1)),
    (0x09, "Long-term fuel trim, bank 2", Reading::Number(|a, _| (a - 128.0) * 100.0 / 128.0, Unit::Percent, 1)),
    (0x11, "Throttle position", Reading::Number(|a, _| a * 100.0 / 255.0, Unit::Percent, 0)),
    (0x0B, "Intake manifold pressure", Reading::Number(|a, _| a, Unit::KiloPascal, 0)),
    (0x10, "Air flow rate", Reading::Number(|a, b| (256.0 * a + b) / 100.0, Unit::GramsPerSecond, 1)),
    (0x0F, "Intake air temperature", Reading::Number(|a, _| a - 40.0, Unit::Celsius, 0)),
    (0x0E, "Timing advance", Reading::Number(|a, _| a / 2.0 - 64.0, Unit::Degrees, 1)),
    (0x1F, "Time since engine start", Reading::Number(|a, b| 256.0 * a + b, Unit::Seconds, 0)),
    (0x2F, "Fuel level", Reading::Number(|a, _| a * 100.0 / 255.0, Unit::Percent, 0)),
    (0x46, "Outside air temperature", Reading::Number(|a, _| a - 40.0, Unit::Celsius, 0)),
    (0x33, "Barometric pressure", Reading::Number(|a, _| a, Unit::KiloPascal, 0)),
    (0x42, "Battery voltage", Reading::Number(|a, b| (256.0 * a + b) / 1000.0, Unit::Volts, 1)),
];

/// A freeze frame value as shown: "2150 RPM", "+7.8%", "21 min 24 s".
fn format_reading(name: &str, scalar: &Scalar, decimals: usize) -> String {
    // Fuel trims are read as "adding" or "taking away" fuel; show the sign.
    if name.contains("fuel trim") {
        return format!("{:+.*}%", decimals, scalar.value);
    }
    if scalar.unit == Unit::Seconds && scalar.value >= 60.0 {
        let seconds = scalar.value as u32;
        return match seconds / 3600 {
            0 => format!("{} min {} s", seconds / 60, seconds % 60),
            hours => format!("{hours} h {} min", seconds % 3600 / 60),
        };
    }
    match scalar.unit {
        Unit::Percent | Unit::Degrees | Unit::Celsius | Unit::Fahrenheit => {
            format!("{:.*}{}", decimals, scalar.value, scalar.unit.as_str())
        }
        unit => format!("{:.*} {}", decimals, scalar.value, unit.as_str()),
    }
}

/// Fuel system status (PID 03, byte A) in plain words.
fn fuel_system_status(a: u8) -> Option<&'static str> {
    Some(match a {
        0x01 => "Open loop (engine still warming up)",
        0x02 => "Closed loop (normal)",
        0x04 => "Open loop (load or deceleration)",
        0x08 => "Open loop (system fault)",
        0x10 => "Closed loop (sensor fault)",
        _ => return None,
    })
}

impl OBD {
    /// The freeze frame: the code that caused it and the conditions saved
    /// with it. `None` when the car has no freeze frame stored.
    ///
    /// Asks which service 02 PIDs the car supports first, then reads only
    /// those of [`FREEZE_FRAME_PIDS`], so a scan stays quick.
    pub fn get_freeze_frame(&mut self) -> Option<FreezeFrame> {
        let code = self.get_freeze_frame_dtc().into_iter().next()?;
        let supported = self.freeze_frame_supported_pids();
        let preferences = self.unit_preferences;

        let mut readings = Vec::new();
        for (pid, name, reading) in FREEZE_FRAME_PIDS.iter() {
            if supported.as_ref().is_some_and(|s| !s.contains(pid)) {
                continue;
            }
            let Some(bytes) = self.freeze_frame_bytes(*pid) else {
                continue;
            };
            let (a, b) = (bytes[0], bytes.get(1).copied().unwrap_or(0));
            let value = match reading {
                Reading::FuelSystem => fuel_system_status(a).map(str::to_string),
                Reading::Number(formula, unit, decimals) => {
                    let scalar = Scalar::new(formula(a as f32, b as f32), *unit, Some(preferences));
                    Some(format_reading(name, &scalar, *decimals))
                }
            };
            if let Some(value) = value {
                readings.push(FreezeFrameReading { name, value });
            }
        }

        Some(FreezeFrame { code: code.dtc, readings })
    }

    /// Service 02 PIDs the car supports (frame 0), from the 00/20/40
    /// bitmaps. `None` when the car doesn't say, so every PID is tried.
    fn freeze_frame_supported_pids(&mut self) -> Option<Vec<u8>> {
        let mut supported = Vec::new();
        let mut base = 0x00u8;
        loop {
            let bytes = self.freeze_frame_bytes(base)?;
            if bytes.len() < 4 {
                return (base > 0).then_some(supported);
            }
            let bits = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
            for i in 0..32u8 {
                if bits & (1 << (31 - i)) != 0 {
                    supported.push(base + i + 1);
                }
            }
            // The last bit says whether the next range is supported.
            let next = base.wrapping_add(0x20);
            if base >= 0x40 || !supported.contains(&next) {
                return Some(supported);
            }
            base = next;
        }
    }

    /// The data bytes of a service 02 reply for `pid`, frame 0: the reply
    /// is `42 <pid> <frame> <data...>`.
    fn freeze_frame_bytes(&mut self, pid: u8) -> Option<Vec<u8>> {
        let raw = self.request_raw(&format!("02{pid:02X}00"));
        reassemble_iso_tp(&raw).into_iter().find_map(|(_, payload, framing)| {
            // Header-less single frames keep their length byte in front.
            let payload = match (framing, payload.first()) {
                (Framing::Bare, Some(len)) if *len as usize == payload.len() - 1 => &payload[1..],
                _ => &payload[..],
            };
            match payload {
                [0x42, p, _frame, data @ ..] if *p == pid && !data.is_empty() => Some(data.to_vec()),
                _ => None,
            }
        })
    }

    /// Get the DTC that caused the freeze frame.
    pub fn get_freeze_frame_dtc(&mut self) -> Vec<TroubleCode> {
        // Reply payload: 42 02 <frame no.> <A> <B>
        let raw = self.request_raw("020200");
        let mut codes = Vec::new();
        for (_, payload, _) in reassemble_iso_tp(&raw) {
            if let [0x42, 0x02, _frame, a, b, ..] = payload[..] {
                if let Some(code) = TroubleCode::from_bytes(a, b, false) {
                    codes.push(code);
                }
            }
        }
        codes
    }

    /// Permanent DTCs (service 0A). These stay until the car's own
    /// monitors confirm the fault is fixed, even after codes are cleared.
    pub fn get_permanant_trouble_codes(&mut self) -> Vec<TroubleCode> {
        let raw = self.request_raw("0A");
        OBD::decode_trouble_codes(&raw, 0x4A, true)
    }

    /// Pending DTCs (service 07): faults seen on the current or last drive
    /// cycle that have not been confirmed yet. They do not turn on the MIL.
    pub fn get_pending_trouble_codes(&mut self) -> Vec<TroubleCode> {
        let raw = self.request_raw("07");
        OBD::decode_trouble_codes(&raw, 0x47, false)
    }

    /// Sends a request and returns the adapter's raw reply text (up to the
    /// `>` prompt), or an empty string on failure.
    ///
    /// In demo mode the reply comes from the recorded requests file, and
    /// while recording it is saved there, like every other request.
    fn request_raw(&mut self, request: &str) -> String {
        let mut command = Command::new_arb(request);
        if self.replay_requests {
            return self
                .get_recorded_response(&command)
                .raw_response
                .unwrap_or_default();
        }

        if let Err(err) = self.send_command(&mut command) {
            println!("when requesting {request}: {err}");
            return String::new();
        }
        let raw = self.read_until(b'>').unwrap_or_default();

        if self.record_requests {
            self.save_request(&command, &Response::new(raw.clone(), raw.clone()));
        }
        raw
    }

    pub fn clear_trouble_codes(&mut self) -> Result<(), Error> {
        let response = self.query(Command::new_svc(b"04"));
        let raw = response.formatted_response.unwrap_or_default();

        // positive response
        if raw == "44" {
            Ok(())
        } else {
            Err(Error::DTCClearFailed(raw))
        }
    }

    // See https://en.wikipedia.org/wiki/OBD-II_PIDs#Service_01_PID_01
    //
    // Common tests incldue 'components, fuel system, misfire'"
    // If a response is invalid, Tests will have the name "Unknown"
    pub fn get_common_tests_status(&mut self) -> [Test; 3] {
        let response = self.query(Command::new_pid(b"0101"));
        if *response.get_payload_size() == 0 {
            return [Test::no_data(); 3];
        }

        let byte = response.a_value() as u32;

        // "For bits indicating test availability a bit set to 1
        // indicates available, whilst for bits indicating test completeness
        // a bit set to 0 indicates complete. "

        let components = Test::new(
            "Components",
            (byte & 0b0000_0100) != 0,
            // '== 0' instead of '!= 0'
            // complete will be true if bit is equal to 0
            (byte & 0b0100_0000) == 0,
        );

        let fuel_system = Test::new(
            "Fuel System",
            (byte & 0b0000_0010) != 0,
            (byte & 0b0010_0000) == 0,
        );

        let misfire = Test::new(
            "Misfire",
            (byte & 0b0000_0001) != 0,
            (byte & 0b0001_0000) == 0,
        );

        [components, fuel_system, misfire]
    }

    // These tests are engine-type specific
    // Tests will differ if the engine type
    // is compression vs. spark ignition
    //
    // For Compression engines, two tests are reserved.
    // If a response is invalid, Tests will have the name "Unknown"
    pub fn get_advanced_tests_status(&mut self) -> [Test; 8] {
        let engine_type = self.get_engine_type();
        let response = self.query(Command::new_pid(b"0101"));
        if *response.get_payload_size() == 0 {
            return [Test::no_data(); 8];
        }

        let c_byte = response.c_value() as u32;
        let d_byte = response.d_value() as u32;

        let mut tests: [Test; 8] = [Test::no_data(); 8];
        for (index, test) in tests.iter_mut().enumerate() {
            let bit = 1 << (7 - index);
            let available = (c_byte & bit) != 0;

            // Complete will only be able to be true if the test is available
            let complete = if available {
                (d_byte & bit) == 0
            } else {
                false
            };

            let name = match engine_type {
                EngineType::SparkIgnition => match index + 1 {
                    1 => "EGR and/or VVT System",
                    2 => "Oxygen Sensor Heater",
                    3 => "Oxygen Sensor",
                    4 => "Gasoline Particulate Filter",
                    5 => "Secondary Air System",
                    6 => "Evaporative System",
                    7 => "Heated Catalyst",
                    8 => "Catalyst",
                    _ => unreachable!(),
                },
                EngineType::CompressionIgnition => match index + 1 {
                    1 => "EGR and/or VVT System",
                    2 => "PM filter monitoring",
                    3 => "Exhaust Gas Sensor",
                    4 | 6 => "Reserved",
                    5 => "Boost Pressure",
                    7 => "NOx/SCR Monitor ",
                    8 => "NMHC Catalyst",
                    _ => unreachable!(),
                },
                _ => "Unknown",
            };

            *test = Test::new(name, available, complete);
        }

        tests
    }

    /// Reads supported Mode 06 monitor IDs, then requests each supported monitor.
    ///
    /// Mode 06 is implemented here for the CAN response format (service 46).
    /// Every request uses request_raw so recording and Demo Mode replay work
    /// the same way as the other diagnostic requests.
    pub fn get_test_results(&mut self) -> Vec<Mode06TestResult> {
        // Explicit non-CAN protocols use the older Mode 06 layout. Protocol 0
        // is automatic selection, so allow it and validate the response format.
        let protocol = self.get_protocol_number();
        if protocol != 0 && !(6..=9).contains(&protocol) {
            return Vec::new();
        }

        let mut supported_mids = Vec::new();

        // Each request reports support for the next 32 monitor IDs:
        // 0600 -> 01-20, 0620 -> 21-40, ... , 06E0 -> E1-FF.
        for base_mid in [0x00, 0x20, 0x40, 0x60, 0x80, 0xA0, 0xC0, 0xE0] {
            let raw = self.request_raw(&format!("06{base_mid:02X}"));
            supported_mids.extend(decode_mode06_supported_mids(&raw, base_mid));
        }

        supported_mids.sort_unstable();
        supported_mids.dedup();

        let mut results = Vec::new();
        for monitor_id in supported_mids {
            let raw = self.request_raw(&format!("06{monitor_id:02X}"));
            results.extend(decode_mode06_results(&raw, monitor_id));
        }

        results
    }

    pub fn has_check_engine_light(&mut self) -> bool {
        let response = self.query(Command::new_pid(b"0101"));
        (response.a_value() as u32 & 0x80) != 0
    }

    pub fn warm_ups_since_codes_cleared(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0130"))
            .map_no_data(|r| Scalar::new(r.a_value(), Unit::NoData, Some(self.unit_preferences)))
    }

    pub fn distance_traveled_since_codes_cleared(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0131")).map_no_data(|r| {
            Scalar::new(
                (256.0 * r.a_value()) + r.b_value(),
                Unit::Kilometers,
                Some(self.unit_preferences),
            )
        })
    }

    pub fn get_num_trouble_codes(&mut self) -> u32 {
        let response = self.query(Command::new_pid(b"0101"));
        response.a_value() as u32 & 0x7F
    }

    /// Stored (confirmed) DTCs, service 03. These are the codes that turn on
    /// the check engine light.
    ///
    /// Always asks every ECU: the MIL count in PID 0101 only reflects the
    /// first ECU to answer, so gating on it can hide e.g. transmission codes.
    pub fn get_trouble_codes(&mut self) -> Vec<TroubleCode> {
        let raw = self.request_raw("03");
        OBD::decode_trouble_codes(&raw, 0x43, false)
    }

    /// Decodes an ELM327 reply to service 03, 07 or 0A into trouble codes.
    ///
    /// `reply_service` is the positive reply byte (0x43, 0x47 or 0x4A).
    /// Handles CAN (11 and 29 bit headers, single and multi-frame ISO-TP,
    /// several ECUs answering at once) and the older J1850/ISO 9141/KWP
    /// format. Codes reported by several ECUs are listed once.
    pub fn decode_trouble_codes(raw: &str, reply_service: u8, permanant: bool) -> Vec<TroubleCode> {
        let mut codes: Vec<TroubleCode> = Vec::new();
        let mut push = |a: u8, b: u8| {
            if let Some(code) = TroubleCode::from_bytes(a, b, permanant) {
                if !codes.iter().any(|c| c.dtc == code.dtc) {
                    codes.push(code);
                }
            }
        };

        let messages: Vec<_> = reassemble_iso_tp(raw)
            .into_iter()
            .filter(|(_, payload, _)| payload.first() == Some(&reply_service))
            .collect();

        // Header-less lines: a 7 byte line can only be legacy (a CAN single
        // frame holds at most 6), so one is enough to decide the whole reply.
        // Otherwise treat them as CAN, but only accept lines whose count byte
        // matches their length, so a cut-off line is dropped, not guessed.
        let bare_is_legacy = messages
            .iter()
            .any(|(_, p, f)| *f == Framing::Bare && p.len() == 7);
        let can_count_ok = |p: &[u8]| p.len() >= 2 && p.len() == 2 + 2 * p[1] as usize;

        for (_ecu, payload, framing) in messages {
            // CAN replies: <service> <count> <A B>...
            // Legacy replies have no count byte: <service> <A B> <A B> <A B>,
            // always exactly 7 bytes; anything else was cut off.
            let skip = match framing {
                Framing::IsoTp => 2,
                Framing::Legacy if payload.len() == 7 => 1,
                Framing::Bare if bare_is_legacy && payload.len() == 7 => 1,
                Framing::Bare if !bare_is_legacy && can_count_ok(&payload) => 2,
                _ => continue,
            };
            let pairs = payload.get(skip..).unwrap_or(&[]);
            for pair in pairs.chunks_exact(2) {
                push(pair[0], pair[1]);
            }
        }

        codes
    }

    pub fn obd_standards(&mut self) -> OBDStandard {
        let response = self.query(Command::new_pid(b"011C"));
        OBDStandard::from_u8(response.a_value() as u8)
    }

    pub fn aux_input_status(&mut self) -> AuxiliaryInputStatus {
        let response = self.query(Command::new_pid(b"011E"));
        let in_use = (response.a_value() as u32 & 1) != 0;

        if in_use {
            AuxiliaryInputStatus::InUse
        } else {
            AuxiliaryInputStatus::NotInUse
        }
    }

    pub fn distance_traveled_with_mil(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0121")).map_no_data(|r| {
            Scalar::new(
                (256.0 * r.a_value()) + r.b_value(),
                Unit::Kilometers,
                Some(self.unit_preferences),
            )
        })
    }

    pub fn time_run_with_mil(&mut self) -> Scalar {
        self.query(Command::new_pid(b"014D")).map_no_data(|r| {
            Scalar::new(
                (256.0 * r.a_value()) + r.b_value(),
                Unit::Minutes,
                Some(self.unit_preferences),
            )
        })
    }

    pub fn control_module_voltage(&mut self) -> Scalar {
        self.query(Command::new_pid(b"0142")).map_no_data(|r| {
            Scalar::new(
                ((256.0 * r.a_value()) + r.b_value()) / 1000.0,
                Unit::Volts,
                Some(self.unit_preferences),
            )
        })
    }

    pub fn time_since_codes_cleared(&mut self) -> Scalar {
        self.query(Command::new_pid(b"014E")).map_no_data(|r| {
            Scalar::new(
                (256.0 * r.a_value()) + r.b_value(),
                Unit::Minutes,
                Some(self.unit_preferences),
            )
        })
    }
}

impl TroubleCode {
    /// Builds a trouble code from its two raw bytes, e.g. `01 33` -> P0133.
    /// Returns `None` for the `00 00` padding ECUs use to fill frames.
    pub fn from_bytes(a: u8, b: u8, permanant: bool) -> Option<Self> {
        if a == 0 && b == 0 {
            return None;
        }
        let category = match a >> 6 {
            0 => TroubleCodeCategory::Powertrain,
            1 => TroubleCodeCategory::Chassis,
            2 => TroubleCodeCategory::Body,
            _ => TroubleCodeCategory::Network,
        };
        let dtc = format!(
            "{}{}{:X}{:02X}",
            category.system_letter(),
            (a >> 4) & 0b11,
            a & 0x0F,
            b
        );
        Some(TroubleCode::new(category, dtc, permanant))
    }
}

/// Response headers of the pre-CAN protocols, as the ELM327 prints them:
/// J1850 PWM `41 6B xx`, J1850 VPW / ISO 9141-2 `48 6B xx`,
/// ISO 14230 KWP `8x F1 xx` (x = length). None of these first bytes is an
/// OBD reply service byte, so a header-less data line cannot match.
fn is_legacy_header(first: &str, second: &str) -> bool {
    match second {
        "6B" => first == "41" || first == "48",
        "F1" => first.len() == 2 && first.starts_with('8'),
        _ => false,
    }
}

/// How a reassembled message was framed on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framing {
    /// CAN with headers, or header-less CAN multi-frame: DTC replies carry a
    /// count byte after the service byte.
    IsoTp,
    /// J1850 / ISO 9141 / KWP with headers: <svc> + 3 code pairs, no count.
    Legacy,
    /// A header-less single line. Could be CAN (<svc> <count> <pairs>) or
    /// legacy (<svc> + 3 pairs); the decoder decides per reply.
    Bare,
}

fn parse_hex_tokens(tokens: &[&str]) -> Option<Vec<u8>> {
    // The ELM327 always prints bytes as two hex digits. Anything else is a
    // cut-off line or adapter text, and must not be read as data.
    tokens
        .iter()
        .map(|t| {
            if t.len() == 2 {
                u8::from_str_radix(t, 16).ok()
            } else {
                None
            }
        })
        .collect()
}

/// Turns the ELM327's text reply into one payload per ECU message.
///
/// Understands, per line:
/// - CAN 11 bit with headers: `7E8 06 43 02 01 33 01 71` (ISO-TP framed)
/// - CAN 29 bit with headers: `18 DA F1 10 06 43 ...` (ISO-TP framed)
/// - J1850 / ISO 9141 / KWP with headers: `48 6B 10 43 01 33 00 00 00 00 CS`
/// - headers off: `43 01 01 33`, or multi-frame `00A` / `0: 43 ...` / `1: ...`
///
/// Lines that are not hex (`SEARCHING...`, `NO DATA`, `STOPPED`) are ignored.
/// Returns `(ecu, payload, framing)` with the ISO-TP PCI bytes removed.
pub(crate) fn reassemble_iso_tp(raw: &str) -> Vec<(String, Vec<u8>, Framing)> {
    // ecu -> (expected length, bytes so far)
    let mut partial: Vec<(String, usize, Vec<u8>)> = Vec::new();
    let mut done: Vec<(String, Vec<u8>, Framing)> = Vec::new();

    let finish_if_complete = |partial: &mut Vec<(String, usize, Vec<u8>)>,
                              done: &mut Vec<(String, Vec<u8>, Framing)>,
                              ecu: &str| {
        if let Some(i) = partial.iter().position(|(e, _, _)| e == ecu) {
            if partial[i].2.len() >= partial[i].1 {
                let (e, len, mut bytes) = partial.remove(i);
                bytes.truncate(len);
                done.push((e, bytes, Framing::IsoTp));
            }
        }
    };

    for line in raw.replace("SEARCHING...", "").split(['\r', '\n']) {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        if tokens.is_empty() {
            continue;
        }

        // Headers off, multi-frame: "00A" then "0: 43 ..." "1: ..."
        if tokens.len() == 1 && tokens[0].len() == 3 {
            if let Ok(len) = usize::from_str_radix(tokens[0], 16) {
                partial.retain(|(e, _, _)| !e.is_empty());
                partial.push((String::new(), len, Vec::new()));
            }
            continue;
        }
        if tokens[0].ends_with(':') {
            if let Some(bytes) = parse_hex_tokens(&tokens[1..]) {
                if let Some(p) = partial.iter_mut().find(|(e, _, _)| e.is_empty()) {
                    p.2.extend(bytes);
                }
                finish_if_complete(&mut partial, &mut done, "");
            }
            continue;
        }

        // Work out the header (if any) and the ISO-TP frame.
        let (ecu, frame, iso_tp): (String, &[&str], bool) = if tokens[0].len() == 3 {
            (tokens[0].to_string(), &tokens[1..], true)
        } else if tokens.len() >= 5 && tokens[0] == "18" && tokens[1] == "DA" {
            (tokens[3].to_string(), &tokens[4..], true)
        } else if tokens.len() >= 5 && is_legacy_header(tokens[0], tokens[1]) {
            // legacy header (3 bytes) + data + checksum
            (tokens[2].to_string(), &tokens[3..tokens.len() - 1], false)
        } else {
            (String::new(), &tokens[..], false)
        };

        let Some(bytes) = parse_hex_tokens(frame) else {
            continue; // not a data line
        };
        if bytes.is_empty() {
            continue;
        }

        if !iso_tp {
            let framing = if ecu.is_empty() {
                Framing::Bare
            } else {
                Framing::Legacy
            };
            done.push((ecu, bytes, framing));
            continue;
        }

        let pci = bytes[0];
        match pci >> 4 {
            // single frame
            0x0 => {
                let len = (pci & 0x0F) as usize;
                let end = (1 + len).min(bytes.len());
                done.push((ecu, bytes[1..end].to_vec(), Framing::IsoTp));
            }
            // first frame
            0x1 if bytes.len() >= 2 => {
                let len = (((pci & 0x0F) as usize) << 8) | bytes[1] as usize;
                partial.retain(|(e, _, _)| *e != ecu);
                partial.push((ecu.clone(), len, bytes[2..].to_vec()));
                finish_if_complete(&mut partial, &mut done, &ecu);
            }
            // consecutive frame
            0x2 => {
                if let Some(p) = partial.iter_mut().find(|(e, _, _)| *e == ecu) {
                    p.2.extend_from_slice(&bytes[1..]);
                }
                finish_if_complete(&mut partial, &mut done, &ecu);
            }
            _ => {} // flow control or junk
        }
    }

    // Only complete ISO-TP messages are valid diagnostic responses.
    // Incomplete first-frame/consecutive-frame sequences are discarded.
    done
}

/// ELM adapters with headers disabled may include the ISO-TP single-frame
/// length byte on a bare line. Normalize that form without changing ordinary
/// headerless payloads, which begin directly with 46.
fn mode06_payload(payload: &[u8], framing: Framing) -> &[u8] {
    if framing == Framing::Bare
        && payload.len() > 1
        && payload.get(1) == Some(&0x46)
        && payload[0] as usize == payload.len() - 1
    {
        &payload[1..]
    } else {
        payload
    }
}

/// Decode the 32-bit supported-MID bitmap returned by 0600, 0620, etc.
/// Bit 31 is the first MID in the range; bit 0 is the last.
fn decode_mode06_supported_mids(raw: &str, base_mid: u8) -> Vec<u8> {
    let mut supported = Vec::new();

    for (_, raw_payload, framing) in reassemble_iso_tp(raw) {
        // Pre-CAN Mode 06 responses use a different record layout and do not
        // carry the CAN UASID field decoded by this implementation.
        if framing == Framing::Legacy {
            continue;
        }
        let payload = mode06_payload(&raw_payload, framing);
        if payload.len() < 6
            || payload.first() != Some(&0x46)
            || payload.get(1) != Some(&base_mid)
        {
            continue;
        }

        for (byte_index, byte) in payload[2..6].iter().enumerate() {
            for bit_index in 0..8 {
                if *byte & (1u8 << (7 - bit_index)) == 0 {
                    continue;
                }

                let mid = base_mid as u16 + 1 + (byte_index as u16 * 8) + bit_index as u16;
                if mid <= u8::MAX as u16 {
                    supported.push(mid as u8);
                }
            }
        }
    }

    supported
}

/// Decode the CAN Mode 06 response for one requested monitor ID.
/// Each test record is: TID, UASID, value(2), minimum(2), maximum(2).
fn decode_mode06_results(raw: &str, requested_mid: u8) -> Vec<Mode06TestResult> {
    let mut results = Vec::new();

    for (ecu, raw_payload, framing) in reassemble_iso_tp(raw) {
        if framing == Framing::Legacy {
            continue;
        }
        let payload = mode06_payload(&raw_payload, framing);
        if payload.len() < 10 || payload[0] != 0x46 || payload[1] != requested_mid {
            continue;
        }

        for record in payload[2..].chunks_exact(8) {
            let test_id = record[0];
            let uasid = record[1];
            let test_value_raw = u16::from_be_bytes([record[2], record[3]]);
            let min_test_limit_raw = u16::from_be_bytes([record[4], record[5]]);
            let max_test_limit_raw = u16::from_be_bytes([record[6], record[7]]);
            let scaling = mode06_scaling(uasid);

            let test_value = scaling.and_then(|uas| uas.apply(test_value_raw));
            let min_test_limit = scaling.and_then(|uas| uas.apply(min_test_limit_raw));
            let max_test_limit = scaling.and_then(|uas| uas.apply(max_test_limit_raw));
            let passed = match (scaling, test_value, min_test_limit, max_test_limit) {
                (Some(uas), Some(value), Some(minimum), Some(maximum))
                    if !uas.bitfield && minimum <= maximum =>
                {
                    Some(value >= minimum && value <= maximum)
                }
                _ => None,
            };

            results.push(Mode06TestResult {
                ecu: ecu.clone(),
                monitor_id: requested_mid,
                test_id,
                unit_and_scaling_id: uasid,
                test_value_raw,
                min_test_limit_raw,
                max_test_limit_raw,
                test_value,
                min_test_limit,
                max_test_limit,
                unit: scaling.map(|uas| uas.unit),
                passed,
            });
        }
    }

    results
}

#[derive(Clone, Copy)]
struct Mode06Scaling {
    signed: bool,
    scale: f64,
    offset: f64,
    unit: &'static str,
    bitfield: bool,
}

impl Mode06Scaling {
    fn numeric(signed: bool, scale: f64, unit: &'static str) -> Self {
        Self { signed, scale, offset: 0.0, unit, bitfield: false }
    }

    fn with_offset(scale: f64, offset: f64, unit: &'static str) -> Self {
        Self { signed: false, scale, offset, unit, bitfield: false }
    }

    fn bitfield() -> Self {
        Self { signed: false, scale: 1.0, offset: 0.0, unit: "bitfield", bitfield: true }
    }

    fn apply(self, raw: u16) -> Option<f64> {
        if self.bitfield {
            return None;
        }
        let value = if self.signed { (raw as i16) as f64 } else { raw as f64 };
        Some(value * self.scale + self.offset)
    }
}

/// Standard UASID definitions. Unknown identifiers remain available as raw
/// values instead of being assigned an assumed unit or signedness.
fn mode06_scaling(uasid: u8) -> Option<Mode06Scaling> {
    use self::Mode06Scaling as S;

    Some(match uasid {
        0x01 => S::numeric(false, 1.0, "count"),
        0x02 => S::numeric(false, 0.1, "count"),
        0x03 => S::numeric(false, 0.01, "count"),
        0x04 => S::numeric(false, 0.001, "count"),
        0x05 => S::numeric(false, 0.0000305, "count"),
        0x06 => S::numeric(false, 0.000305, "count"),
        0x07 => S::numeric(false, 0.25, "rpm"),
        0x08 => S::numeric(false, 0.01, "km/h"),
        0x09 => S::numeric(false, 1.0, "km/h"),
        0x0A => S::numeric(false, 0.122, "mV"),
        0x0B => S::numeric(false, 0.001, "V"),
        0x0C => S::numeric(false, 0.01, "V"),
        0x0D => S::numeric(false, 0.00390625, "mA"),
        0x0E => S::numeric(false, 0.001, "A"),
        0x0F => S::numeric(false, 0.01, "A"),
        0x10 => S::numeric(false, 1.0, "ms"),
        0x11 => S::numeric(false, 100.0, "ms"),
        0x12 => S::numeric(false, 1.0, "s"),
        0x13 => S::numeric(false, 1.0, "mΩ"),
        0x14 => S::numeric(false, 1.0, "Ω"),
        0x15 => S::numeric(false, 1.0, "kΩ"),
        0x16 => S::with_offset(0.1, -40.0, "°C"),
        0x17 => S::numeric(false, 0.01, "kPa"),
        0x18 => S::numeric(false, 0.0117, "kPa"),
        0x19 => S::numeric(false, 0.079, "kPa"),
        0x1A => S::numeric(false, 1.0, "kPa"),
        0x1B => S::numeric(false, 10.0, "kPa"),
        0x1C => S::numeric(false, 0.01, "degree"),
        0x1D => S::numeric(false, 0.5, "degree"),
        0x1E => S::numeric(false, 0.0000305, "ratio"),
        0x1F => S::numeric(false, 0.05, "ratio"),
        0x20 => S::numeric(false, 0.00390625, "ratio"),
        0x21 => S::numeric(false, 1.0, "mHz"),
        0x22 => S::numeric(false, 1.0, "Hz"),
        0x23 => S::numeric(false, 1.0, "kHz"),
        0x24 => S::numeric(false, 1.0, "count"),
        0x25 => S::numeric(false, 1.0, "km"),
        0x26 => S::numeric(false, 0.1, "mV/ms"),
        0x27 => S::numeric(false, 0.01, "g/s"),
        0x28 => S::numeric(false, 1.0, "g/s"),
        0x29 => S::numeric(false, 0.25, "Pa/s"),
        0x2A => S::numeric(false, 0.001, "kg/h"),
        0x2B => S::numeric(false, 1.0, "count"),
        0x2C => S::numeric(false, 0.01, "g/cylinder"),
        0x2D => S::numeric(false, 0.01, "mg/stroke"),
        0x2E => S::bitfield(),
        0x2F => S::numeric(false, 0.01, "%"),
        0x30 => S::numeric(false, 0.001526, "%"),
        0x31 => S::numeric(false, 0.001, "L"),
        0x32 => S::numeric(false, 0.0000305, "in"),
        0x33 => S::numeric(false, 0.00024414, "ratio"),
        0x34 => S::numeric(false, 1.0, "min"),
        0x35 => S::numeric(false, 10.0, "ms"),
        0x36 => S::numeric(false, 0.01, "g"),
        0x37 => S::numeric(false, 0.1, "g"),
        0x38 => S::numeric(false, 1.0, "g"),
        0x39 => S::with_offset(0.01, -327.68, "%"),
        0x3A => S::numeric(false, 0.001, "g"),
        0x3B => S::numeric(false, 0.0001, "g"),
        0x3C => S::numeric(false, 0.1, "µs"),
        0x3D => S::numeric(false, 0.01, "mA"),
        0x3E => S::numeric(false, 0.00006103516, "mm²"),
        0x3F => S::numeric(false, 0.01, "L"),
        0x40 => S::numeric(false, 1.0, "ppm"),
        0x41 => S::numeric(false, 0.01, "µA"),
        0x81 => S::numeric(true, 1.0, "count"),
        0x82 => S::numeric(true, 0.1, "count"),
        0x83 => S::numeric(true, 0.01, "count"),
        0x84 => S::numeric(true, 0.001, "count"),
        0x85 => S::numeric(true, 0.0000305, "count"),
        0x86 => S::numeric(true, 0.000305, "count"),
        0x87 => S::numeric(true, 1.0, "ppm"),
        0x8A => S::numeric(true, 0.122, "mV"),
        0x8B => S::numeric(true, 0.001, "V"),
        0x8C => S::numeric(true, 0.01, "V"),
        0x8D => S::numeric(true, 0.00390625, "mA"),
        0x8E => S::numeric(true, 0.001, "A"),
        0x90 => S::numeric(true, 1.0, "ms"),
        0x96 => S::numeric(true, 0.1, "°C"),
        0x99 => S::numeric(true, 0.1, "kPa"),
        0x9C => S::numeric(true, 0.01, "degree"),
        0x9D => S::numeric(true, 0.5, "degree"),
        0xA8 => S::numeric(true, 1.0, "g/s"),
        0xA9 => S::numeric(true, 0.25, "Pa/s"),
        0xAD => S::numeric(true, 0.01, "mg/stroke"),
        0xAE => S::numeric(true, 0.1, "mg/stroke"),
        0xAF => S::numeric(true, 0.01, "%"),
        0xB0 => S::numeric(true, 0.003052, "%"),
        0xB1 => S::numeric(true, 2.0, "mV/s"),
        0xFC => S::numeric(true, 0.01, "kPa"),
        0xFD => S::numeric(true, 0.001, "kPa"),
        0xFE => S::numeric(true, 0.25, "Pa"),
        _ => return None,
    })
}

#[cfg(test)]
mod dtc_tests {
    use super::*;

    fn names(codes: &[TroubleCode]) -> Vec<String> {
        codes.iter().map(|c| c.dtc.clone()).collect()
    }

    #[test]
    fn real_golf_no_codes() {
        // Captured from a 2013 Golf 2.5 (engine 7E8 + transmission 7E9).
        let raw = "7E9 02 43 00 \r7E8 02 43 00 \r\r";
        assert!(OBD::decode_trouble_codes(raw, 0x43, false).is_empty());
        let raw = "7E9 02 4A 00 \r7E8 02 4A 00 \r\r";
        assert!(OBD::decode_trouble_codes(raw, 0x4A, true).is_empty());
    }

    #[test]
    fn one_code_single_frame() {
        let raw = "SEARCHING...\r7E8 04 43 01 01 33 \r7E9 02 43 00 \r";
        assert_eq!(
            names(&OBD::decode_trouble_codes(raw, 0x43, false)),
            ["P0133"]
        );
    }

    #[test]
    fn two_codes_with_43_inside_a_code() {
        // P0143 contains the byte 0x43, which the old decoder split on.
        let raw = "7E8 06 43 02 01 43 03 00 \r";
        assert_eq!(
            names(&OBD::decode_trouble_codes(raw, 0x43, false)),
            ["P0143", "P0300"]
        );
    }

    #[test]
    fn multi_frame_from_two_ecus_interleaved() {
        // Engine: 4 codes (10 bytes, multi-frame). Transmission: 1 code.
        let raw =
            "7E8 10 0A 43 04 01 71 01 72 \r7E9 04 43 01 07 30 \r7E8 21 03 00 C1 23 00 00 00 \r";
        assert_eq!(
            names(&OBD::decode_trouble_codes(raw, 0x43, false)),
            ["P0730", "P0171", "P0172", "P0300", "U0123"]
        );
    }

    #[test]
    fn categories_and_permanent_flag() {
        let raw = "7E8 08 4A 03 41 23 81 00 D0 01 \r";
        let codes = OBD::decode_trouble_codes(raw, 0x4A, true);
        assert_eq!(names(&codes), ["C0123", "B0100", "U1001"]);
        assert!(codes.iter().all(|c| c.permanant));
    }

    #[test]
    fn headers_off_formats() {
        assert_eq!(
            names(&OBD::decode_trouble_codes("43 01 01 33 \r", 0x43, false)),
            ["P0133"]
        );
        let raw = "00A \r0: 43 04 01 71 01 72 \r1: 03 00 C1 23 00 00 00 \r";
        assert_eq!(
            names(&OBD::decode_trouble_codes(raw, 0x43, false)),
            ["P0171", "P0172", "P0300", "U0123"]
        );
    }

    #[test]
    fn legacy_protocol_with_headers() {
        // J1850-style: 3 header bytes, 3 DTC slots, checksum.
        let raw = "48 6B 10 43 01 33 03 00 00 00 9A \r";
        assert_eq!(
            names(&OBD::decode_trouble_codes(raw, 0x43, false)),
            ["P0133", "P0300"]
        );
    }

    #[test]
    fn pending_and_errors_are_ignored() {
        assert!(OBD::decode_trouble_codes("NO DATA\r", 0x43, false).is_empty());
        assert!(OBD::decode_trouble_codes("CAN ERROR\r", 0x43, false).is_empty());
        assert!(OBD::decode_trouble_codes("", 0x43, false).is_empty());
        // a 07 reply is not mistaken for stored codes
        assert!(OBD::decode_trouble_codes("7E8 04 47 01 01 33 \r", 0x43, false).is_empty());
        assert_eq!(
            names(&OBD::decode_trouble_codes(
                "7E8 04 47 01 01 33 \r",
                0x47,
                false
            )),
            ["P0133"]
        );
    }
}

#[cfg(test)]
mod mode06_tests {
    use super::*;

    #[test]
    fn supported_mid_bitmap_uses_msb_first_and_handles_range_end() {
        let raw = "7E8 06 46 00 80 00 00 01 \r";
        assert_eq!(decode_mode06_supported_mids(raw, 0x00), [0x01, 0x20]);
    }

    #[test]
    fn supported_mid_bitmap_accepts_headerless_single_frame_length() {
        let raw = "06 46 00 80 00 00 01\r";
        assert_eq!(decode_mode06_supported_mids(raw, 0x00), [0x01, 0x20]);
    }

    #[test]
    fn decodes_mode06_record_and_scales_count_values() {
        // 46 21, TID 80, UASID 24 (count), value 100, min 0, max 200.
        let raw = "7E8 10 0A 46 21 80 24 00 64\r7E8 21 00 00 00 C8 00 00 00\r";
        let results = decode_mode06_results(raw, 0x21);

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].ecu, "7E8");
        assert_eq!(results[0].monitor_id, 0x21);
        assert_eq!(results[0].test_id, 0x80);
        assert_eq!(results[0].unit_and_scaling_id, 0x24);
        assert_eq!(results[0].test_value_raw, 100);
        assert_eq!(results[0].min_test_limit_raw, 0);
        assert_eq!(results[0].max_test_limit_raw, 200);
        assert_eq!(results[0].test_value, Some(100.0));
        assert_eq!(results[0].unit, Some("count"));
        assert_eq!(results[0].passed, Some(true));
    }

    #[test]
    fn decodes_multiple_records_and_signed_values() {
        let raw = concat!(
            "7E8 10 12 46 21 80 24 00 64\r",
            "7E8 21 00 00 00 C8 81 81 FF\r",
            "7E8 22 9C FF FF 00 00 00 00\r"
        );
        let results = decode_mode06_results(raw, 0x21);

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].test_value, Some(100.0));
        assert_eq!(results[0].passed, Some(true));
        assert_eq!(results[1].test_value, Some(-100.0));
        assert_eq!(results[1].min_test_limit, Some(-1.0));
        assert_eq!(results[1].max_test_limit, Some(0.0));
        assert_eq!(results[1].passed, Some(false));
    }

    #[test]
    fn keeps_results_separate_for_multiple_ecus() {
        let raw = concat!(
            "7E8 10 0A 46 21 80 24 00 64\r",
            "7E9 10 0A 46 21 80 24 00 32\r",
            "7E8 21 00 00 00 C8 00 00 00\r",
            "7E9 21 00 00 00 64 00 00 00\r"
        );
        let results = decode_mode06_results(raw, 0x21);

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].ecu, "7E8");
        assert_eq!(results[0].test_value, Some(100.0));
        assert_eq!(results[1].ecu, "7E9");
        assert_eq!(results[1].test_value, Some(50.0));
    }

    #[test]
    fn preserves_raw_values_when_uasid_is_unknown() {
        let raw = "7E8 10 0A 46 21 01 7F 12 34\r7E8 21 56 78 9A BC 00 00 00\r";
        let results = decode_mode06_results(raw, 0x21);

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].test_value_raw, 0x1234);
        assert_eq!(results[0].min_test_limit_raw, 0x5678);
        assert_eq!(results[0].max_test_limit_raw, 0x9ABC);
        assert_eq!(results[0].test_value, None);
        assert_eq!(results[0].unit, None);
        assert_eq!(results[0].passed, None);
    }

    #[test]
    fn ignores_wrong_mid_negative_and_truncated_responses() {
        assert!(decode_mode06_results("NO DATA\r", 0x21).is_empty());
        assert!(decode_mode06_results("7E8 06 46 22 80 24 00 64 00\r", 0x21).is_empty());
        assert!(decode_mode06_results("7E8 06 46 21 80 24 00 64 00\r", 0x21).is_empty());
    }

    #[test]
    fn rejects_incomplete_isotp_multiframe_response() {
        // The first frame declares a 20-byte payload, but only 13 bytes arrive.
        // Those bytes contain enough data to look like one complete test record.
        let raw = concat!(
            "7E8 10 14 46 21 80 24 00 64\r",
            "7E8 21 00 00 00 C8 00 00 00\r"
        );

        assert!(
            decode_mode06_results(raw, 0x21).is_empty(),
            "incomplete ISO-TP response must not produce Mode 06 records"
        );
    }
}

#[cfg(test)]
#[path = "dtc_rigorous_tests.rs"]
mod dtc_rigorous_tests;
