//! Shared application state.

use crate::autosave::BackupStatus;
use crate::error::AppResult;
use crate::notebook::NoteBook;
use crate::notes::{self, NoteStore};
use crate::settings::{self, Settings};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use tauri::Wry;
use tauri::menu::CheckMenuItem;

#[derive(Clone)]
pub struct TrayChecks {
    pub autostart: CheckMenuItem<Wry>,
    pub context_menu: CheckMenuItem<Wry>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub tray_checks: Mutex<Option<TrayChecks>>,
    pub note_counter: AtomicU32,
    pub book: NoteBook,
    pub backup: Mutex<BackupStatus>,
    /// Held while a backup is being made: one at a time.
    pub backup_running: Mutex<()>,
    /// Notes changed since the last backup.
    pub backup_pending: AtomicBool,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        let s = settings::load(&data_dir);
        let mut store = NoteStore::load(&data_dir);
        store.purge_old(notes::now_ms());
        let dropped = store.drop_empty_folder_notes();
        Self {
            data_dir,
            settings: Mutex::new(s),
            tray_checks: Mutex::new(None),
            note_counter: AtomicU32::new(0),
            book: NoteBook::new(store, dropped > 0),
            backup: Mutex::new(BackupStatus::default()),
            backup_running: Mutex::new(()),
            backup_pending: AtomicBool::new(false),
        }
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Runs `f` on the notes and marks them as needing to be saved (see [`NoteBook::edit`]).
    pub fn edit_notes<R>(&self, f: impl FnOnce(&mut NoteStore) -> R) -> AppResult<R> {
        self.book.edit(f)
    }

    /// Runs `f` on the notes without marking them changed (see [`NoteBook::read`]).
    pub fn read_notes<R>(&self, f: impl FnOnce(&NoteStore) -> R) -> AppResult<R> {
        self.book.read(f)
    }

    /// Has the notes written to disk now, in the background.
    pub fn save_soon(&self) {
        self.book.save_soon();
    }

    /// Writes the notes to disk if anything changed since the last write, and waits for it.
    /// Never call this on the thread that runs the windows, except when the program ends.
    pub fn flush_notes(&self) {
        if self.book.flush(|n| notes::save(&self.data_dir, n)) {
            self.backup_pending.store(true, Ordering::Release);
        }
    }

    /// A new unique note id (letters and digits only, so it is safe in a window label).
    pub fn next_note_id(&self) -> String {
        let n = self.note_counter.fetch_add(1, Ordering::Relaxed);
        format!("{:x}{:03x}", notes::now_ms(), n % 4096)
    }
}
