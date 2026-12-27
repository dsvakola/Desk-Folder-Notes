//! The notes in memory, and the writing of them to disk.
//!
//! Every key pressed in a note ends up here, on the thread that runs all windows. Writing the
//! file can take seconds while the disk is busy (a program being built, a large copy), so the
//! notes are locked only while they are read or changed, never while the file is written.

use crate::error::{AppError, AppResult};
use crate::notes::{Note, NoteStore};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

pub struct NoteBook {
    notes: Mutex<NoteStore>,
    /// Changed since the last write.
    dirty: AtomicBool,
    /// Held while the file is written: one writer at a time, so an older copy can never
    /// replace a newer one.
    writing: Mutex<()>,
    /// True when the saver should not wait for its next round.
    hurry: Mutex<bool>,
    bell: Condvar,
}

fn busy() -> AppError {
    AppError::Other("Notes are busy; please try again.".into())
}

impl NoteBook {
    pub fn new(notes: NoteStore, dirty: bool) -> Self {
        Self {
            notes: Mutex::new(notes),
            dirty: AtomicBool::new(dirty),
            writing: Mutex::new(()),
            hurry: Mutex::new(false),
            bell: Condvar::new(),
        }
    }

    /// Runs `f` on the notes and marks them as needing to be saved. Everybody else waits
    /// meanwhile, so `f` must not touch the disk or ask a window for anything.
    pub fn edit<R>(&self, f: impl FnOnce(&mut NoteStore) -> R) -> AppResult<R> {
        let mut g = self.notes.lock().map_err(|_| busy())?;
        let r = f(&mut g);
        self.dirty.store(true, Ordering::Release);
        Ok(r)
    }

    /// Runs `f` on the notes without marking them changed. As quick as `edit` has to be.
    pub fn read<R>(&self, f: impl FnOnce(&NoteStore) -> R) -> AppResult<R> {
        let g = self.notes.lock().map_err(|_| busy())?;
        Ok(f(&g))
    }

    /// A copy of all notes, for slow work such as writing them to disk.
    pub fn copy(&self) -> AppResult<Vec<Note>> {
        self.read(|s| s.notes.clone())
    }

    /// Hands a copy of the notes to `write` if anything changed since the last write. When this
    /// returns, every change made before the call is on disk (or `write` failed; the next call
    /// tries again). Returns whether the notes were written now.
    pub fn flush(&self, write: impl FnOnce(&[Note]) -> AppResult<()>) -> bool {
        let Ok(_one) = self.writing.lock() else {
            return false;
        };
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return false;
        }
        let done = self.copy().and_then(|notes| write(&notes)).is_ok();
        if !done {
            self.dirty.store(true, Ordering::Release);
        }
        done
    }

    /// Asks the saver to write now instead of at its next round. Returns at once.
    pub fn save_soon(&self) {
        if let Ok(mut g) = self.hurry.lock() {
            *g = true;
        }
        self.bell.notify_all();
    }

    /// The saver's pause between two rounds: ends early when a save is asked for.
    pub fn pause(&self, long: Duration) {
        let Ok(g) = self.hurry.lock() else {
            std::thread::sleep(long);
            return;
        };
        if let Ok((mut g, _)) = self.bell.wait_timeout_while(g, long, |hurry| !*hurry) {
            *g = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes;
    use std::sync::Arc;
    use std::time::Instant;

    fn note(id: &str) -> Note {
        Note {
            id: id.into(),
            ..Note::default()
        }
    }

    #[test]
    fn typing_never_waits_for_a_slow_disk() {
        let book = Arc::new(NoteBook::new(NoteStore::default(), true));
        let writer = Arc::clone(&book);
        let disk = std::thread::spawn(move || {
            writer.flush(|_| {
                std::thread::sleep(Duration::from_millis(600));
                Ok(())
            })
        });
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        book.edit(|s| s.notes.push(note("a"))).unwrap();
        assert_eq!(book.read(|s| s.notes.len()).unwrap(), 1);
        let took = start.elapsed();
        assert!(disk.join().unwrap());
        assert!(took < Duration::from_millis(100), "typing waited {took:?}");
    }

    #[test]
    fn a_change_made_during_a_write_is_written_next() {
        let book = NoteBook::new(NoteStore::default(), true);
        assert!(book.flush(|n| {
            assert!(n.is_empty());
            book.edit(|s| s.notes.push(note("late"))).map(|_| ())
        }));
        let mut seen = 0;
        assert!(book.flush(|n| {
            seen = n.len();
            Ok(())
        }));
        assert_eq!(seen, 1);
        // Nothing new: nothing is written.
        assert!(!book.flush(|_| panic!("nothing changed")));
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let book = NoteBook::new(NoteStore::default(), true);
        assert!(!book.flush(|_| Err(AppError::Other("disk full".into()))));
        assert!(book.flush(|_| Ok(())));
    }

    #[test]
    fn flush_returns_only_when_everything_is_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let book = Arc::new(NoteBook::new(NoteStore::default(), false));
        book.edit(|s| s.notes.push(note("first"))).unwrap();
        let (writer, path) = (Arc::clone(&book), dir.path().to_path_buf());
        let slow = std::thread::spawn(move || {
            writer.flush(|n| {
                std::thread::sleep(Duration::from_millis(200));
                notes::save(&path, n)
            })
        });
        std::thread::sleep(Duration::from_millis(50));
        book.edit(|s| s.notes.push(note("second"))).unwrap();
        // The later flush waits for the running one and then writes the newer notes.
        assert!(book.flush(|n| notes::save(dir.path(), n)));
        assert_eq!(NoteStore::load(dir.path()).notes.len(), 2);
        slow.join().unwrap();
        assert_eq!(NoteStore::load(dir.path()).notes.len(), 2);
    }

    #[test]
    fn asking_for_a_save_ends_the_pause() {
        let book = Arc::new(NoteBook::new(NoteStore::default(), false));
        // Asked before the pause starts: it is not forgotten.
        book.save_soon();
        let start = Instant::now();
        book.pause(Duration::from_secs(5));
        assert!(start.elapsed() < Duration::from_secs(1));
        // Asked while the saver waits.
        let other = Arc::clone(&book);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            other.save_soon();
        });
        let start = Instant::now();
        book.pause(Duration::from_secs(5));
        assert!(start.elapsed() < Duration::from_secs(1));
        t.join().unwrap();
        // Not asked: the full pause.
        let start = Instant::now();
        book.pause(Duration::from_millis(80));
        assert!(start.elapsed() >= Duration::from_millis(75));
    }
}
