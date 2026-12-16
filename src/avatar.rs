//! Avatar packs: PNG + JSON manifest (docs/avatar-pack-spec.md).
//! Loading happens once at startup; a bad pack is an Err the caller
//! turns into the embedded default robot, never a crash.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// Pack id used in settings/tray for the embedded default robot.
pub const EMBEDDED_PACK_ID: &str = "";

const EMBEDDED_MANIFEST: &str = include_str!("../assets/avatars/default-robot/avatar.json");
const EMBEDDED_PNG: &[u8] = include_bytes!("../assets/avatars/default-robot/robot_sheet.png");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub name: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub fps: u32,
    pub sprite_sheet: String,
    pub states: BTreeMap<String, StateSpec>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct StateSpec {
    pub row: u32,
    pub frames: u32,
}

/// A decoded avatar pack: manifest + straight-alpha RGBA pixels.
pub struct Avatar {
    pub manifest: Manifest,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

impl Avatar {
    pub fn frame_width(&self) -> u32 {
        self.manifest.frame_width
    }

    pub fn frame_height(&self) -> u32 {
        self.manifest.frame_height
    }

    /// Spec for a state, falling back to `idle` when the pack omits it.
    pub fn spec_for(&self, state: &str) -> &StateSpec {
        self.manifest
            .states
            .get(state)
            .or_else(|| self.manifest.states.get("idle"))
            .expect("validated manifest always has idle")
    }

    pub fn frame_count(&self, state: &str) -> u32 {
        self.spec_for(state).frames.max(1)
    }

    pub fn fps(&self) -> u32 {
        self.manifest.fps.clamp(1, 12)
    }
}

/// One discovered pack folder (display name best-effort from its manifest).
#[derive(Clone, Debug)]
pub struct PackInfo {
    /// Folder name — the id persisted in settings.
    pub id: String,
    pub display_name: String,
    pub dir: PathBuf,
}

/// Validate a manifest against a decoded sheet size (pure; unit-tested).
pub fn validate_manifest(m: &Manifest, sheet_w: u32, sheet_h: u32) -> Result<(), String> {
    if m.name.trim().is_empty() {
        return Err("name is empty".into());
    }
    if !(16..=256).contains(&m.frame_width) || !(16..=256).contains(&m.frame_height) {
        return Err(format!(
            "frame size {}x{} outside 16..=256",
            m.frame_width, m.frame_height
        ));
    }
    if !(1..=24).contains(&m.fps) {
        return Err(format!("fps {} outside 1..=24", m.fps));
    }
    if !is_plain_filename(&m.sprite_sheet) {
        return Err(format!(
            "spriteSheet {:?} is not a plain .png filename",
            m.sprite_sheet
        ));
    }
    if !sheet_w.is_multiple_of(m.frame_width) || !sheet_h.is_multiple_of(m.frame_height) {
        return Err(format!(
            "sheet {sheet_w}x{sheet_h} is not a multiple of frame {}x{}",
            m.frame_width, m.frame_height
        ));
    }
    for required in ["idle", "walk"] {
        if !m.states.contains_key(required) {
            return Err(format!("missing required state {required:?}"));
        }
    }
    let rows = sheet_h / m.frame_height;
    for (name, spec) in &m.states {
        if spec.frames == 0 {
            return Err(format!("state {name:?} has zero frames"));
        }
        if spec.row >= rows {
            return Err(format!(
                "state {name:?} row {} outside sheet ({} rows)",
                spec.row, rows
            ));
        }
        if (spec.frames as u64) * (m.frame_width as u64) > sheet_w as u64 {
            return Err(format!(
                "state {name:?} needs {}px width, sheet is {sheet_w}px",
                spec.frames * m.frame_width
            ));
        }
    }
    Ok(())
}

/// A bare file name like `robot_sheet.png` — no separators, no traversal.
pub fn is_plain_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':'])
        && name.to_ascii_lowercase().ends_with(".png")
}

/// Load and validate a pack folder (`<dir>/avatar.json` + sheet PNG).
pub fn load_pack(dir: &Path) -> Result<Avatar, String> {
    let manifest_text = std::fs::read_to_string(dir.join("avatar.json"))
        .map_err(|e| format!("cannot read avatar.json in {}: {e}", dir.display()))?;
    let manifest: Manifest =
        serde_json::from_str(&manifest_text).map_err(|e| format!("avatar.json invalid: {e}"))?;
    let sheet_path = dir.join(&manifest.sprite_sheet);
    // Belt and braces: the joined path must stay inside the pack folder.
    if sheet_path.parent() != Some(dir) {
        return Err("spriteSheet escapes the pack folder".into());
    }
    let png_bytes = std::fs::read(&sheet_path)
        .map_err(|e| format!("cannot read {}: {e}", sheet_path.display()))?;
    let (rgba, width, height) = decode_png(&png_bytes)?;
    validate_manifest(&manifest, width, height)?;
    Ok(Avatar {
        manifest,
        rgba,
        width,
        height,
    })
}

/// The embedded default robot (always available, always valid).
pub fn load_embedded() -> Result<Avatar, String> {
    let manifest: Manifest =
        serde_json::from_str(EMBEDDED_MANIFEST).map_err(|e| format!("embedded manifest: {e}"))?;
    let (rgba, width, height) = decode_png(EMBEDDED_PNG)?;
    validate_manifest(&manifest, width, height)?;
    Ok(Avatar {
        manifest,
        rgba,
        width,
        height,
    })
}

/// Decode PNG bytes to straight-alpha RGBA. Anything else is rejected.
pub fn decode_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("PNG header invalid: {e}"))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG has no frame buffer".to_string())?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("PNG frame invalid: {e}"))?;
    buf.truncate(info.buffer_size());
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "expected RGBA8 PNG, got {:?}/{:?}",
            info.color_type, info.bit_depth
        ));
    }
    // Frame slicing indexes width*height*4 bytes; never trust a short buffer.
    let expected = (info.width as usize)
        .checked_mul(info.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "PNG dimensions overflow".to_string())?;
    if buf.len() != expected {
        return Err(format!(
            "PNG decoded to {} bytes, expected {expected}",
            buf.len()
        ));
    }
    Ok((buf, info.width, info.height))
}

/// Discover pack folders under `<root>/Avatars/` in each root, in order.
/// Folders whose manifest does not parse are still listed (selection falls
/// back to the embedded robot with a log entry).
pub fn discover_packs(roots: &[PathBuf]) -> Vec<PackInfo> {
    let mut packs: Vec<PackInfo> = Vec::new();
    for root in roots {
        let avatars_dir = root.join("Avatars");
        let Ok(entries) = std::fs::read_dir(&avatars_dir) else {
            continue;
        };
        let mut dirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.join("avatar.json").is_file())
            .collect();
        dirs.sort();
        for dir in dirs {
            let Some(id) = dir.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            if packs.iter().any(|p| p.id == id) {
                continue; // earlier root wins
            }
            let display_name = std::fs::read_to_string(dir.join("avatar.json"))
                .ok()
                .and_then(|text| serde_json::from_str::<Manifest>(&text).ok())
                .map(|m| m.name)
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| id.clone());
            packs.push(PackInfo {
                id,
                display_name,
                dir,
            });
        }
    }
    packs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        let mut states = BTreeMap::new();
        states.insert("idle".into(), StateSpec { row: 0, frames: 4 });
        states.insert("walk".into(), StateSpec { row: 1, frames: 6 });
        Manifest {
            name: "Test Bot".into(),
            frame_width: 48,
            frame_height: 48,
            fps: 10,
            sprite_sheet: "sheet.png".into(),
            states,
        }
    }

    #[test]
    fn valid_manifest_passes() {
        // 6 frames x 48px = 288 wide; 2 rows x 48px = 96 tall.
        assert!(validate_manifest(&manifest(), 288, 96).is_ok());
    }

    #[test]
    fn rejects_bad_frame_size_and_fps() {
        let mut m = manifest();
        m.frame_width = 8;
        assert!(validate_manifest(&m, 288, 96).is_err());
        let mut m = manifest();
        m.fps = 99;
        assert!(validate_manifest(&m, 288, 96).is_err());
    }

    #[test]
    fn rejects_missing_required_states() {
        let mut m = manifest();
        m.states.remove("walk");
        assert!(validate_manifest(&m, 288, 96).is_err());
    }

    #[test]
    fn rejects_states_outside_sheet() {
        let mut m = manifest();
        m.states.get_mut("walk").unwrap().frames = 7; // 7*48 > 288
        assert!(validate_manifest(&m, 288, 96).is_err());
        let mut m = manifest();
        m.states.get_mut("idle").unwrap().row = 5; // only 2 rows
        assert!(validate_manifest(&m, 288, 96).is_err());
    }

    #[test]
    fn rejects_non_multiple_sheet_and_traversal() {
        assert!(validate_manifest(&manifest(), 100, 96).is_err());
        let mut m = manifest();
        m.sprite_sheet = "../evil.png".into();
        assert!(validate_manifest(&m, 288, 96).is_err());
        let mut m = manifest();
        m.sprite_sheet = "sheet.jpg".into();
        assert!(validate_manifest(&m, 288, 96).is_err());
    }

    #[test]
    fn embedded_default_pack_is_valid() {
        let avatar = load_embedded().expect("embedded pack must load");
        assert_eq!(avatar.frame_count("walk"), 6);
        assert_eq!(avatar.frame_count("sleep"), 3);
        assert_eq!(avatar.frame_count("missing-state"), 4); // falls back to idle
    }
}
