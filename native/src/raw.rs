use serde::{Deserialize, Serialize};
use std::{
    fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::Mutex,
};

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

static DISK_CACHE: Mutex<()> = Mutex::new(());
const DISK_BUDGET: u64 = 2 * 1024 * 1024 * 1024;

fn cache_path(path: &Path, settings: &str) -> Option<PathBuf> {
    let metadata = path.metadata().ok()?;
    let mut key = std::collections::hash_map::DefaultHasher::new();
    (
        "raw-v1-libraw-1.6.0",
        path,
        metadata.len(),
        metadata.modified().ok()?,
        settings,
    )
        .hash(&mut key);
    let dir = dirs::cache_dir()?.join("Lith Native").join("raw-v1");
    fs::create_dir_all(&dir).ok()?;
    Some(dir.join(format!("{:016x}.png", key.finish())))
}

fn load_cache(path: &Path) -> Option<image::DynamicImage> {
    let file = fs::File::open(path).ok()?;
    let decoded =
        image::ImageReader::with_format(std::io::BufReader::new(&file), image::ImageFormat::Png)
            .decode()
            .ok()?;
    let _ = file.set_modified(std::time::SystemTime::now());
    Some(decoded)
}

fn store_cache(path: &Path, output: &Path) -> std::io::Result<()> {
    let _guard = DISK_CACHE.lock().unwrap();
    let dir = path.parent().unwrap();
    let incoming = output.metadata()?.len();
    if incoming > DISK_BUDGET {
        return Ok(());
    }
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            let name = path.file_stem()?.to_str()?;
            if path.extension()? != "png"
                || name.len() != 16
                || !name.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            let metadata = entry.metadata().ok()?;
            metadata
                .is_file()
                .then_some((metadata.modified().ok(), metadata.len(), path))
        })
        .collect();
    entries.sort_unstable();
    let mut total = entries.iter().map(|(_, len, _)| *len).sum::<u64>();
    for (_, len, old) in entries {
        if total + incoming <= DISK_BUDGET {
            break;
        }
        if fs::remove_file(old).is_ok() {
            total -= len;
        }
    }
    if total + incoming <= DISK_BUDGET {
        let mut staging = tempfile::NamedTempFile::new_in(dir)?;
        std::io::copy(&mut fs::File::open(output)?, &mut staging)?;
        staging.persist(path)?;
    }
    Ok(())
}

pub fn decode(
    path: &Path,
    settings: Settings,
    half: bool,
) -> crate::engine::anyhow_result::Result<image::DynamicImage> {
    let absolute = path.canonicalize()?;
    let settings_json = serde_json::to_string(&settings)?;
    let persistent = (!half)
        .then(|| cache_path(&absolute, &settings_json))
        .flatten();
    if let Some(image) = persistent.as_deref().and_then(load_cache) {
        return Ok(image);
    }
    let exe = std::env::current_exe()?;
    let parent = exe.parent().unwrap_or(Path::new("."));
    let root = std::iter::once(parent.join("raw-runtime"))
        .chain(parent.ancestors().map(|p| p.join("node_modules")))
        .find(|p| p.join("libraw-wasm").is_dir() && p.join("pngjs").is_dir())
        .ok_or("RAW decoder files were not found. Keep the raw-runtime folder beside Lith.")?;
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
        .arg(settings_json)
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
    let decoded = image::ImageReader::open(&output)?.decode()?;
    if let Some(path) = persistent {
        let _ = store_cache(&path, &output);
    }
    Ok(decoded)
}
