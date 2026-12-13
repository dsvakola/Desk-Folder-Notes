//! Shared application state.

use crate::autosave::BackupStatus;
use crate::error::{AppError, AppResult};
use crate::notes::NoteStore;
use crate::settings::{self, Settings};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::Wry;
use tauri::menu::CheckMenuItem;

pub struct TrayChecks {
    pub autostart: CheckMenuItem<Wry>,
    pub context_menu: CheckMenuItem<Wry>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub tray_checks: Mutex<Option<TrayChecks>>,
    pub note_counter: AtomicU32,
    pub notes: Mutex<NoteStore>,
    pub notes_dirty: AtomicBool,
    pub backup: Mutex<BackupStatus>,
    /// Notes changed since the last backup.
    pub backup_pending: AtomicBool,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        let s = settings::load(&data_dir);
        let mut notes = NoteStore::load(&data_dir);
        notes.purge_old(crate::notes::now_ms());
        let dropped = notes.drop_empty_folder_notes();
        Self {
            data_dir,
            settings: Mutex::new(s),
            tray_checks: Mutex::new(None),
            note_counter: AtomicU32::new(0),
            notes: Mutex::new(notes),
            notes_dirty: AtomicBool::new(dropped > 0),
            backup: Mutex::new(BackupStatus::default()),
            backup_pending: AtomicBool::new(false),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Runs `f` on the notes and marks them as needing to be saved.
    pub fn edit_notes<R>(&self, f: impl FnOnce(&mut NoteStore) -> R) -> AppResult<R> {
        let mut g = self
            .notes
            .lock()
            .map_err(|_| AppError::Other("Notes are busy; please try again.".into()))?;
        let r = f(&mut g);
        self.notes_dirty.store(true, Ordering::Release);
        Ok(r)
    }

    /// Runs `f` on the notes without marking them changed.
    pub fn read_notes<R>(&self, f: impl FnOnce(&NoteStore) -> R) -> AppResult<R> {
        let g = self
            .notes
            .lock()
            .map_err(|_| AppError::Other("Notes are busy; please try again.".into()))?;
        Ok(f(&g))
    }

    /// Writes the notes to disk if anything changed since the last write.
    pub fn flush_notes(&self) {
        if self.notes_dirty.swap(false, Ordering::AcqRel) {
            let result = self.read_notes(|n| n.save(&self.data_dir));
            if matches!(result, Ok(Ok(()))) {
                self.backup_pending.store(true, Ordering::Release);
            } else {
                // Try again at the next flush.
                self.notes_dirty.store(true, Ordering::Release);
            }
        }
    }

    /// A new unique note id (letters and digits only, so it is safe in a window label).
    pub fn next_note_id(&self) -> String {
        let n = self.note_counter.fetch_add(1, Ordering::Relaxed);
        format!("{:x}{:03x}", crate::notes::now_ms(), n % 4096)
    }
}
