//! User settings, stored as JSON in the app data folder with atomic writes.

use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FILE_NAME: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "New Desk & Folder Note" entry on the desktop and folder right-click menus.
    pub context_menu_enabled: bool,
    /// Start the program when the user signs in to Windows.
    pub autostart_enabled: bool,
    /// Set once the first-run defaults have been applied.
    pub first_run_done: bool,
    /// Copy the notes to the backup folder automatically.
    pub backup_enabled: bool,
    /// Backup folder chosen by the user; empty means Documents\Desk and Folder Notes Backup.
    pub backup_path: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            context_menu_enabled: true,
            autostart_enabled: true,
            first_run_done: false,
            backup_enabled: true,
            backup_path: String::new(),
        }
    }
}

/// Loads settings from `dir`. A missing file gives the defaults.
/// A damaged file is kept as `settings.json.bad` and the defaults are used.
pub fn load(dir: &Path) -> Settings {
    let path = dir.join(FILE_NAME);
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(s) => s,
            Err(_) => {
                let _ = fs::rename(&path, dir.join(format!("{FILE_NAME}.bad")));
                Settings::default()
            }
        },
        Err(_) => Settings::default(),
    }
}

/// Saves settings to `dir` atomically (temporary file, flush, then rename).
pub fn save(dir: &Path, settings: &Settings) -> AppResult<()> {
    let json = serde_json::to_vec_pretty(settings)?;
    write_atomic(&dir.join(FILE_NAME), &json)
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp: PathBuf = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()), Settings::default());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings {
            context_menu_enabled: false,
            autostart_enabled: true,
            first_run_done: true,
            backup_enabled: false,
            backup_path: "D:\\Backups".into(),
        };
        save(dir.path(), &s).unwrap();
        assert_eq!(load(dir.path()), s);
        assert!(!dir.path().join("settings.tmp").exists());
    }

    #[test]
    fn save_creates_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a").join("b");
        save(&nested, &Settings::default()).unwrap();
        assert!(nested.join(FILE_NAME).exists());
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), b"{ not json").unwrap();
        assert_eq!(load(dir.path()), Settings::default());
        assert!(dir.path().join("settings.json.bad").exists());
    }

    #[test]
    fn missing_fields_take_defaults() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), br#"{"firstRunDone":true}"#).unwrap();
        let s = load(dir.path());
        assert!(s.first_run_done);
        assert!(s.context_menu_enabled);
    }
}
