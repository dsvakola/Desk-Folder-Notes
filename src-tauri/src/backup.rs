//! Backup files: the notes are copied to a folder the user chooses, as dated JSON files.
//! Only the newest few are kept, and nothing is written when nothing changed.

use crate::error::{AppError, AppResult};
use crate::notes::{Note, NoteKind, NoteStore};
use crate::settings::write_atomic;
use std::fs;
use std::path::{Path, PathBuf};

/// Number of backup files kept in the folder; older ones are removed.
pub const KEEP: usize = 30;
const PREFIX: &str = "DeskFolderNotes_Backup_";
const EXT: &str = "json";

/// The folder used when the user has not chosen one: Documents\Desk and Folder Notes Backup.
pub fn default_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Documents").join("Desk and Folder Notes Backup")
}

/// The folder in use: the chosen one, or the default when `chosen` is empty.
pub fn effective_dir(chosen: &str) -> PathBuf {
    let t = chosen.trim();
    if t.is_empty() {
        default_dir()
    } else {
        PathBuf::from(t)
    }
}

/// Backup file name for a time stamp such as `2026-12-13_09-30-05`.
pub fn file_name(stamp: &str) -> String {
    format!("{PREFIX}{stamp}.{EXT}")
}

#[cfg_attr(windows, allow(dead_code))]
/// UTC time stamp `YYYY-MM-DD_HH-MM-SS` for a time in milliseconds since 1970.
pub fn stamp_utc(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Civil date from a day count (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}_{:02}-{:02}-{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn is_backup(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(&format!(".{EXT}")))
}

/// Backup files in `dir`, oldest first (the time stamp in the name sorts by time).
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    v.retain(|p| is_backup(p));
    v.sort();
    v
}

/// Writes `bytes` as a new backup in `dir` unless the newest backup already holds exactly
/// that. Returns the new file, or `None` when nothing needed saving. Older backups beyond
/// [`KEEP`] are removed.
pub fn write(dir: &Path, bytes: &[u8], stamp: &str) -> AppResult<Option<PathBuf>> {
    fs::create_dir_all(dir)?;
    let files = list(dir);
    if let Some(last) = files.last()
        && fs::read(last).is_ok_and(|b| b == bytes)
    {
        return Ok(None);
    }
    let mut path = dir.join(file_name(stamp));
    // Two backups in the same second: do not overwrite the first.
    let mut n = 1;
    while path.exists() {
        path = dir.join(file_name(&format!("{stamp}-{n}")));
        n += 1;
    }
    write_atomic(&path, bytes)?;
    let files = list(dir);
    if files.len() > KEEP {
        for old in &files[..files.len() - KEEP] {
            let _ = fs::remove_file(old);
        }
    }
    Ok(Some(path))
}

/// Checks that `dir` can be created and written to.
pub fn check_writable(dir: &Path) -> AppResult<()> {
    fs::create_dir_all(dir).map_err(|e| AppError::Other(format!("Cannot use that folder: {e}")))?;
    let probe = dir.join(".desk-folder-notes-write-test");
    fs::write(&probe, b"ok")
        .map_err(|e| AppError::Other(format!("Cannot write to that folder: {e}")))?;
    let _ = fs::remove_file(&probe);
    Ok(())
}

/// Reads a backup file into a note store.
pub fn read(path: &Path) -> AppResult<NoteStore> {
    let text = fs::read_to_string(path)?;
    NoteStore::parse(&text)
        .ok_or_else(|| AppError::Other("That file is not a Desk & Folder Notes backup.".into()))
}

/// Adds the notes of `backup` that are missing here, and takes the backup's copy of a note
/// that is newer than ours. Restored desktop notes stay closed (find them in the notes list).
/// Returns how many notes were added or updated.
pub fn merge(store: &mut NoteStore, backup: NoteStore) -> usize {
    let mut changed = 0;
    for mut b in backup.notes {
        match store.notes.iter_mut().find(|n| n.id == b.id) {
            None => {
                if b.kind == NoteKind::Desktop {
                    b.open = false;
                }
                store.notes.push(b);
                changed += 1;
            }
            Some(mine) if b.updated > mine.updated => {
                let keep: Note = mine.clone();
                b.open = keep.open;
                b.x = keep.x;
                b.y = keep.y;
                b.width = keep.width;
                b.height = keep.height;
                b.placed = keep.placed;
                *mine = b;
                changed += 1;
            }
            Some(_) => {}
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, updated: u64) -> Note {
        Note {
            id: id.into(),
            updated,
            ..Note::default()
        }
    }

    #[test]
    fn stamp_is_a_valid_date() {
        assert_eq!(stamp_utc(0), "1970-01-01_00-00-00");
        assert_eq!(stamp_utc(1_781_352_605_000), "2026-06-13_12-10-05");
        assert_eq!(stamp_utc(951_782_400_000), "2000-02-29_00-00-00");
    }

    #[test]
    fn writes_and_skips_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let a = write(d.path(), b"one", "2026-01-01_10-00-00").unwrap();
        assert!(a.is_some());
        assert!(
            write(d.path(), b"one", "2026-01-01_10-05-00")
                .unwrap()
                .is_none()
        );
        assert!(
            write(d.path(), b"two", "2026-01-01_10-10-00")
                .unwrap()
                .is_some()
        );
        assert_eq!(list(d.path()).len(), 2);
    }

    #[test]
    fn same_second_does_not_overwrite() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), b"one", "s").unwrap();
        write(d.path(), b"two", "s").unwrap();
        assert_eq!(list(d.path()).len(), 2);
    }

    #[test]
    fn keeps_only_the_newest() {
        let d = tempfile::tempdir().unwrap();
        for i in 0..(KEEP + 5) {
            write(
                d.path(),
                format!("v{i}").as_bytes(),
                &format!("2026-01-01_10-{i:02}-00"),
            )
            .unwrap();
        }
        let files = list(d.path());
        assert_eq!(files.len(), KEEP);
        assert!(files[0].to_string_lossy().contains("10-05-00"));
    }

    #[test]
    fn other_files_are_left_alone() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("holiday.json"), b"x").unwrap();
        write(d.path(), b"one", "a").unwrap();
        assert_eq!(list(d.path()).len(), 1);
        assert!(d.path().join("holiday.json").exists());
    }

    #[test]
    fn merge_adds_missing_and_newer() {
        let mut mine = NoteStore {
            notes: vec![note("a", 10), note("b", 50)],
        };
        let mut open = note("c", 5);
        open.open = true;
        let theirs = NoteStore {
            notes: vec![note("a", 20), note("b", 40), open],
        };
        assert_eq!(merge(&mut mine, theirs), 2);
        assert_eq!(mine.get("a").unwrap().updated, 20);
        assert_eq!(mine.get("b").unwrap().updated, 50);
        assert!(!mine.get("c").unwrap().open);
        assert_eq!(mine.notes.len(), 3);
    }

    #[test]
    fn unwritable_folder_is_reported() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("f");
        fs::write(&file, b"x").unwrap();
        assert!(check_writable(&file.join("sub")).is_err());
        assert!(check_writable(&d.path().join("ok")).is_ok());
    }

    #[test]
    fn read_rejects_other_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.json");
        fs::write(&p, b"[1,2]").unwrap();
        assert!(read(&p).is_err());
    }
}
