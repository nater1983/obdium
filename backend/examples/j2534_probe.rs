//! Standalone CLI sharing the same J2534 implementation as OBDium.
#[cfg(target_os = "linux")]
#[path = "../src/j2534/probe.rs"]
mod probe;

#[cfg(target_os = "linux")]
mod linux {
    pub fn run() -> Result<(), String> {
        let mut args = std::env::args_os().skip(1);
        let path = args.next().ok_or("usage: j2534_probe /absolute/path/to/library.so [--probe | --can-rx BAUD | --obd-check | --iso15765-check] [--wait SECONDS]")?;
        let (probe, can_baud, obd_check, native_iso) = match args.next() {
            None => (false, None, false, false),
            Some(flag) if flag == "--probe" => (true, None, false, false),
            Some(flag) if flag == "--obd-check" => (true, None, true, false),
            Some(flag) if flag == "--iso15765-check" => (true, None, true, true),
            Some(flag) if flag == "--can-rx" => {
                let baud = args.next().and_then(|v| v.to_str()?.parse::<u32>().ok())
                    .filter(|v| matches!(v, 125000 | 250000 | 500000 | 1000000))
                    .ok_or("expected CAN baud: 125000, 250000, 500000 or 1000000")?;
                (true, Some(baud), false, false)
            }
            _ => return Err("expected --probe, --can-rx BAUD, --obd-check or --iso15765-check".into()),
        };
        let can_baud = if obd_check { Some(500000) } else { can_baud };
        let wait = match args.next() {
            None => if can_baud.is_some() { super::probe::DEFAULT_CAN_WAIT } else { 0 },
            Some(flag) if flag == "--wait" => args.next()
                .and_then(|v| v.to_str()?.parse::<u64>().ok())
                .ok_or("expected --wait SECONDS (0–300)")?,
            _ => return Err("expected optional --wait SECONDS".into()),
        };
        if args.next().is_some() {
            return Err("unexpected extra argument".into());
        }
        if native_iso {
            super::probe::iso15765_check(std::path::Path::new(&path), wait, &mut |line| println!("{line}"))
        } else {
            super::probe::probe_with_wait(std::path::Path::new(&path), probe, can_baud, obd_check, wait, &mut |line| println!("{line}"))
        }
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    if let Err(err) = linux::run() {
        eprintln!("J2534 probe failed: {err}");
        std::process::exit(1);
    }
    #[cfg(not(target_os = "linux"))]
    {
        eprintln!("This probe currently supports Linux only.");
        std::process::exit(1);
    }
}
