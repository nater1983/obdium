//! Linux J2534-1 v04.04 smoke probe. No vehicle messages are transmitted.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

#[cfg(target_os = "linux")]
mod linux {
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
        _library: Library,
    }
    impl Api {
        fn load(path: &Path) -> Result<Self, String> {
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
                println!("PASS: {name}");
            }
            // SAFETY: trusted library must implement the documented v04.04 C ABI.
            Ok(Self {
                open: unsafe { std::mem::transmute::<*mut c_void, Open>(library.symbol("PassThruOpen")?) },
                close: unsafe { std::mem::transmute::<*mut c_void, Close>(library.symbol("PassThruClose")?) },
                version: unsafe { std::mem::transmute::<*mut c_void, Version>(library.symbol("PassThruReadVersion")?) },
                ioctl: unsafe { std::mem::transmute::<*mut c_void, Ioctl>(library.symbol("PassThruIoctl")?) },
                last_error: unsafe { std::mem::transmute::<*mut c_void, LastError>(library.symbol("PassThruGetLastError")?) },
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
        fn inspect(&self) -> Result<(), String> {
            let mut fw = [0 as c_char; 80];
            let mut dll = [0 as c_char; 80];
            let mut api = [0 as c_char; 80];
            self.api.check("PassThruReadVersion", unsafe {
                (self.api.version)(self.id, fw.as_mut_ptr(), dll.as_mut_ptr(), api.as_mut_ptr())
            })?;
            println!("firmware={} dll={} api={}", string(&fw), string(&dll), string(&api));
            // OpenPort's documented smoke test accepts channel 0 for READ_VBATT.
            // Other vendors may require a connected channel; no channel is opened here.
            let mut mv: u32 = 0;
            self.api.check("READ_VBATT", unsafe {
                (self.api.ioctl)(0, READ_VBATT, ptr::null(), (&mut mv as *mut u32).cast())
            })?;
            println!("Battery voltage: {mv} mV");
            Ok(())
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

    pub fn run() -> Result<(), String> {
        let mut args = std::env::args_os().skip(1);
        let path = args.next().ok_or("usage: j2534_probe /absolute/path/to/library.so [--probe]")?;
        let probe = match args.next() {
            None => false,
            Some(flag) if flag == "--probe" => true,
            _ => return Err("expected optional --probe".into()),
        };
        if args.next().is_some() {
            return Err("unexpected extra argument".into());
        }
        let api = Api::load(Path::new(&path))?;
        println!("J2534 library loaded");
        if probe {
            let dev = api.open()?;
            println!("Opened device {}", dev.id);
            let result = dev.inspect();
            let closed = dev.close();
            if closed.is_ok() { println!("Device closed"); }
            result.and(closed)?;
        }
        Ok(())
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
