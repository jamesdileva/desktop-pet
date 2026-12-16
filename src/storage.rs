//! Local persistence in %LocalAppData%\DesktopPet\ (architecture §4).
//! Nothing here may live in the repo/install folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Settings {
    /// Pack folder id; `None` = embedded default robot.
    #[serde(default)]
    pub avatar: Option<String>,
    /// Last pet window X position (physical px), restored on launch.
    #[serde(default)]
    pub x: Option<i32>,
}

/// `%LocalAppData%\DesktopPet\`, creating it if needed.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join("DesktopPet");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn load_settings(dir: &Path) -> Settings {
    std::fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Write via temp file + rename so a crash mid-write never truncates settings.
pub fn save_settings(dir: &Path, settings: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("settings.json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_string_pretty(settings).unwrap_or_default(),
    )?;
    std::fs::rename(&tmp, dir.join("settings.json"))
}

/// Append a line to `pet.log` (one of the few places failures are surfaced).
pub fn log_line(dir: &Path, message: &str) {
    use std::io::Write;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("pet.log"))
    {
        let _ = writeln!(file, "[{secs}] {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip_and_missing_file_defaults() {
        let dir = std::env::temp_dir().join(format!("desktop-pet-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(load_settings(&dir).avatar.is_none());

        let settings = Settings {
            avatar: Some("my-cat".into()),
            x: Some(640),
        };
        save_settings(&dir, &settings).unwrap();
        let loaded = load_settings(&dir);
        assert_eq!(loaded.avatar.as_deref(), Some("my-cat"));
        assert_eq!(loaded.x, Some(640));

        // Overwrite via temp+rename must work when the file already exists.
        save_settings(
            &dir,
            &Settings {
                avatar: None,
                x: None,
            },
        )
        .unwrap();
        assert!(load_settings(&dir).avatar.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
