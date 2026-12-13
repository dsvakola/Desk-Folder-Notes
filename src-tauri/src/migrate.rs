//! Brings the notes over from the program's earlier name ("Memory Notes").

use std::fs;
use std::path::Path;

/// Data folder name used by the earlier versions, next to the current one.
const OLD_FOLDER: &str = "com.vidyasagaracademy.memory-notes";
const FILES: [&str; 2] = ["notes.json", "settings.json"];

/// Copies notes and settings from the earlier data folder when this one has no notes yet.
/// Returns whether anything was copied. The earlier folder is left untouched.
pub fn from_earlier_name(data_dir: &Path) -> bool {
    let Some(parent) = data_dir.parent() else {
        return false;
    };
    let old = parent.join(OLD_FOLDER);
    if data_dir.join("notes.json").exists() || !old.join("notes.json").exists() {
        return false;
    }
    if fs::create_dir_all(data_dir).is_err() {
        return false;
    }
    let mut copied = false;
    for name in FILES {
        let (from, to) = (old.join(name), data_dir.join(name));
        if from.is_file() && !to.exists() && fs::copy(&from, &to).is_ok() {
            copied = true;
        }
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_once_and_keeps_the_old_folder() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join(OLD_FOLDER);
        let new = root.path().join("com.vidyasagaracademy.desk-folder-notes");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("notes.json"), b"{\"notes\":[]}").unwrap();
        fs::write(old.join("settings.json"), b"{}").unwrap();
        assert!(from_earlier_name(&new));
        assert!(new.join("notes.json").exists() && new.join("settings.json").exists());
        assert!(old.join("notes.json").exists());
        // Already there: nothing is overwritten.
        fs::write(new.join("notes.json"), b"mine").unwrap();
        assert!(!from_earlier_name(&new));
        assert_eq!(fs::read(new.join("notes.json")).unwrap(), b"mine");
    }

    #[test]
    fn nothing_to_copy_when_no_earlier_folder() {
        let root = tempfile::tempdir().unwrap();
        assert!(!from_earlier_name(&root.path().join("x")));
    }
}
