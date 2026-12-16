//! Scratchpad pure logic: checklist row normalisation and drag-drop
//! appends. Window/control handling lives in `main` (Win32 message loop).

use crate::storage::{self, ChecklistItem};
use std::path::Path;

/// Fixed number of editable checklist rows in the scratchpad card.
pub const CHECKLIST_ROWS: usize = 5;

/// Pad/truncate loaded items to exactly `CHECKLIST_ROWS` row values
/// (text, done) for display.
pub fn row_values(items: &[ChecklistItem]) -> Vec<(String, bool)> {
    let mut rows: Vec<(String, bool)> = items
        .iter()
        .take(CHECKLIST_ROWS)
        .map(|i| (i.text.clone(), i.done))
        .collect();
    rows.resize_with(CHECKLIST_ROWS, || (String::new(), false));
    rows
}

/// Collect row control values back into items, trimming trailing empty
/// rows (a blank row in the middle keeps its position).
pub fn collect_items(row_values: &[(String, bool)]) -> Vec<ChecklistItem> {
    let mut items: Vec<ChecklistItem> = row_values
        .iter()
        .take(CHECKLIST_ROWS)
        .map(|(text, done)| ChecklistItem {
            text: text.trim().to_string(),
            done: *done,
        })
        .collect();
    while items.last().is_some_and(|i| i.text.is_empty()) {
        items.pop();
    }
    items
}

/// Append dropped file paths to the scratchpad, one per line,
/// creating the note if needed. Empty drops are a no-op.
pub fn append_drop_paths(dir: &Path, paths: &[String]) -> std::io::Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut text = storage::load_scratchpad_text(dir);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    for path in paths {
        text.push_str(path);
        text.push('\n');
    }
    storage::save_scratchpad_text(dir, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(text: &str, done: bool) -> ChecklistItem {
        ChecklistItem {
            text: text.into(),
            done,
        }
    }

    #[test]
    fn rows_pad_to_five() {
        let rows = row_values(&[item("a", true)]);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], ("a".to_string(), true));
        assert_eq!(rows[4], (String::new(), false));
    }

    #[test]
    fn collect_trims_trailing_but_keeps_middle_empties() {
        let rows = vec![
            ("one".to_string(), false),
            (String::new(), false),
            ("three".to_string(), true),
            (String::new(), false),
            ("  ".to_string(), false),
        ];
        let items = collect_items(&rows);
        assert_eq!(items.len(), 3);
        assert_eq!(items[2].text, "three");
        assert!(items[2].done);
        assert_eq!(collect_items(&[]), Vec::new());
    }

    #[test]
    fn append_paths_creates_and_separates() {
        let dir = std::env::temp_dir().join(format!("desktop-pet-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        append_drop_paths(&dir, &[]).unwrap();
        assert_eq!(storage::load_scratchpad_text(&dir), "");

        append_drop_paths(&dir, &[r"C:\a.txt".into(), r"D:\b c.txt".into()]).unwrap();
        assert_eq!(
            storage::load_scratchpad_text(&dir),
            "C:\\a.txt\nD:\\b c.txt\n"
        );

        // Existing note without trailing newline gets one inserted.
        storage::save_scratchpad_text(&dir, "no-newline").unwrap();
        append_drop_paths(&dir, &[r"E:\d.txt".into()]).unwrap();
        assert_eq!(
            storage::load_scratchpad_text(&dir),
            "no-newline\nE:\\d.txt\n"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
