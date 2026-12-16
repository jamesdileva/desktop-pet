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
    /// Opt-in "start with Windows" (ADR-0002). Default false; the HKCU Run
    /// value is written only when the user enables it in the tray menu.
    #[serde(default)]
    pub start_with_windows: bool,
    /// Perch on the active window's title bar (Sprint 3). Default true.
    #[serde(default = "default_true")]
    pub perch_enabled: bool,
    /// Free Roam (Sprint 5.1): when on, the pet stays on the window it was
    /// dropped on instead of following the foreground window. Default false
    /// (Follow mode). Invariant: free_roam implies perch_enabled.
    #[serde(default)]
    pub free_roam: bool,
}

fn default_true() -> bool {
    true
}

/// One micro-checklist entry (persisted in checklist.json).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub text: String,
    #[serde(default)]
    pub done: bool,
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

fn default_settings() -> Settings {
    Settings {
        perch_enabled: true,
        ..Default::default()
    }
}

pub fn load_settings(dir: &Path) -> Settings {
    let mut settings = std::fs::read_to_string(dir.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(default_settings);
    // Invariant: Free Roam is a perch sub-mode (hand-edited files may not hold it).
    if settings.free_roam {
        settings.perch_enabled = true;
    }
    settings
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

/// Write via temp file + rename (same crash-safety as settings).
fn write_atomic(dir: &Path, filename: &str, contents: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{filename}.tmp"));
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, dir.join(filename))
}

/// Scratchpad contents (missing file = empty note).
pub fn load_scratchpad_text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("scratchpad.md")).unwrap_or_default()
}

pub fn save_scratchpad_text(dir: &Path, text: &str) -> std::io::Result<()> {
    write_atomic(dir, "scratchpad.md", text)
}

/// Checklist entries (missing/corrupt file = no items).
pub fn load_checklist(dir: &Path) -> Vec<ChecklistItem> {
    std::fs::read_to_string(dir.join("checklist.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_checklist(dir: &Path, items: &[ChecklistItem]) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(items).unwrap_or_else(|_| "[]".into());
    write_atomic(dir, "checklist.json", &json)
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
            start_with_windows: true,
            perch_enabled: true,
            free_roam: true,
        };
        save_settings(&dir, &settings).unwrap();
        let loaded = load_settings(&dir);
        assert_eq!(loaded.avatar.as_deref(), Some("my-cat"));
        assert_eq!(loaded.x, Some(640));
        assert!(loaded.start_with_windows);
        assert!(loaded.perch_enabled);
        assert!(loaded.free_roam);

        // Overwrite via temp+rename must work when the file already exists.
        save_settings(
            &dir,
            &Settings {
                avatar: None,
                x: None,
                start_with_windows: false,
                perch_enabled: true,
                free_roam: false,
            },
        )
        .unwrap();
        assert!(load_settings(&dir).avatar.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scratchpad_and_checklist_roundtrip() {
        let dir = std::env::temp_dir().join(format!("desktop-pet-test2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_scratchpad_text(&dir), "");
        assert!(load_checklist(&dir).is_empty());

        save_scratchpad_text(&dir, "# hello\n").unwrap();
        assert_eq!(load_scratchpad_text(&dir), "# hello\n");

        let items = vec![
            ChecklistItem {
                text: "ship it".into(),
                done: true,
            },
            ChecklistItem {
                text: "pet the cat".into(),
                done: false,
            },
        ];
        save_checklist(&dir, &items).unwrap();
        assert_eq!(load_checklist(&dir), items);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
