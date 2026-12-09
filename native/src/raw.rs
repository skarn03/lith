use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXTENSIONS: &[&str] = &[
    "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "raw", "dng",
    "pef", "ptx", "srw", "rwl", "3fr", "fff", "iiq", "kdc", "dcr", "mos", "mrw", "erf", "mef",
];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub wb: Balance,
    pub temperature: f32,
    pub tint: f32,
    pub exposure: f32,
    pub highlight: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wb: Balance::Camera,
            temperature: 0.0,
            tint: 0.0,
            exposure: 0.0,
            highlight: 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Balance {
    #[default]
    Camera,
    Auto,
    Custom,
}

pub fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|v| v.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn decode(
    path: &Path,
    settings: Settings,
    half: bool,
) -> crate::engine::anyhow_result::Result<image::DynamicImage> {
    let exe = std::env::current_exe()?;
    let parent = exe.parent().unwrap_or(Path::new("."));
    let root = std::iter::once(parent.join("raw-runtime"))
        .chain(parent.ancestors().map(|p| p.join("node_modules")))
        .find(|p| p.join("libraw-wasm").is_dir() && p.join("pngjs").is_dir())
        .ok_or("RAW decoder files were not found. Keep the raw-runtime folder beside Lith.")?;
    let absolute = path.canonicalize()?;
    let mut settings_json = serde_json::to_value(settings)?;
    settings_json["version"] = 2.into();
    let temporary = tempfile::tempdir()?;
    let output = temporary.path().join("developed.png");
    let script = temporary.path().join("develop.cjs");
    std::fs::write(&script, include_bytes!("raw_helper.cjs"))?;
    let bundled = parent.join(if cfg!(windows) { "node.exe" } else { "node" });
    let host = std::env::var_os("LITH_RAW_NODE");
    let node = if let Some(host) = &host {
        PathBuf::from(host)
    } else if bundled.is_file() {
        bundled
    } else {
        PathBuf::from("node")
    };
    let mut command = std::process::Command::new(node);
    if host.is_some() {
        command.env("ELECTRON_RUN_AS_NODE", "1");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = command
        .arg(&script)
        .arg(root)
        .arg(absolute)
        .arg(&output)
        .arg(settings_json.to_string())
        .arg(if half { "1" } else { "0" })
        .output()
        .map_err(|e| format!("Could not start the RAW decoder: {e}"))?;
    if !result.status.success() {
        return Err(format!(
            "RAW development failed: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        )
        .into());
    }
    Ok(image::ImageReader::open(output)?.decode()?)
}
