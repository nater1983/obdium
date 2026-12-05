use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::{Path, PathBuf}};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
struct Descriptor {
    name: String,
    #[serde(default)]
    vendor: String,
    function_lib: String,
    #[serde(default)]
    can: bool,
    #[serde(default)]
    iso15765: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Driver {
    pub name: String,
    pub vendor: String,
    pub library: PathBuf,
    pub descriptor: PathBuf,
    pub can: bool,
    pub iso15765: bool,
}

fn read_driver(path: &Path, home: Option<&Path>) -> Option<Driver> {
    use std::io::Read;
    if !fs::metadata(path).ok()?.is_file() { return None; }
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() { return None; }
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 65536 { return None; }
    let d: Descriptor = serde_json::from_slice(&bytes).ok()?;
    let lib = if let Some(rest) = d.function_lib.strip_prefix("~/") {
        home?.join(rest)
    } else {
        PathBuf::from(&d.function_lib)
    };
    if !lib.is_absolute() { return None; }
    let library = fs::canonicalize(lib).ok()?;
    if !library.is_file() || d.name.trim().is_empty() { return None; }
    Some(Driver { name: d.name, vendor: d.vendor, library,
        descriptor: path.to_path_buf(), can: d.can, iso15765: d.iso15765 })
}

pub fn discover() -> Vec<Driver> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs = vec![PathBuf::from("/usr/share/passthru"),
        PathBuf::from("/usr/local/share/passthru"), PathBuf::from("/etc/passthru")];
    if let Some(home) = &home { dirs.push(home.join(".passthru")); }
    let mut seen = HashSet::new();
    let mut drivers = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json")).collect();
        paths.sort();
        for path in paths {
            if let Some(driver) = read_driver(&path, home.as_deref()) {
                if seen.insert(driver.library.clone()) { drivers.push(driver); }
            }
        }
    }
    drivers
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_relative_library_and_malformed_descriptor() {
        let dir = std::env::temp_dir().join(format!("obdium-j2534-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("openport2.json");
        fs::write(&path, r#"{"NAME":"test","FUNCTION_LIB":"relative.so"}"#).unwrap();
        assert!(read_driver(&path, None).is_none());
        fs::write(&path, b"not json").unwrap();
        assert!(read_driver(&path, None).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
