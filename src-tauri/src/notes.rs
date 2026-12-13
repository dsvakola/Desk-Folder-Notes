//! The saved notes: text, colour, size and position, stored as JSON in the app
//! data folder with atomic writes.

use crate::error::AppResult;
use crate::settings::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE_NAME: &str = "notes.json";
/// Number of colours the note menu offers (the first is the default).
pub const COLOUR_COUNT: u8 = 7;
pub const DEFAULT_WIDTH: f64 = 320.0;
pub const DEFAULT_HEIGHT: f64 = 320.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoteKind {
    #[default]
    Desktop,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Note {
    pub id: String,
    pub kind: NoteKind,
    /// Folder the note belongs to (empty for desktop notes).
    pub path: String,
    /// Formatted text (a small safe subset of HTML).
    pub html: String,
    /// The same text without formatting, used for the list and search.
    pub text: String,
    pub colour: u8,
    /// Shown on screen (closing a note with X only hides it; it stays in the list).
    pub open: bool,
    /// Outer position in physical pixels on the virtual screen.
    pub x: i32,
    pub y: i32,
    /// Size in logical (DPI-independent) pixels.
    pub width: f64,
    pub height: f64,
    /// Whether `x` and `y` have been set yet.
    pub placed: bool,
    /// Unix milliseconds.
    pub created: u64,
    pub updated: u64,
}

impl Default for Note {
    fn default() -> Self {
        Self {
            id: String::new(),
            kind: NoteKind::Desktop,
            path: String::new(),
            html: String::new(),
            text: String::new(),
            colour: 0,
            open: true,
            x: 0,
            y: 0,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            placed: false,
            created: 0,
            updated: 0,
        }
    }
}

/// One line of the notes list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteSummary {
    pub id: String,
    pub kind: NoteKind,
    pub path: String,
    pub title: String,
    pub snippet: String,
    pub colour: u8,
    pub open: bool,
    pub updated: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct NotesFile {
    version: u32,
    notes: Vec<Note>,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Default)]
pub struct NoteStore {
    pub notes: Vec<Note>,
}

impl NoteStore {
    /// Loads the notes from `dir`. A missing file gives an empty store; a damaged
    /// file is kept as `notes.json.bad` so nothing is lost silently.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);
        let Ok(text) = fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str::<NotesFile>(&text) {
            Ok(f) => Self { notes: f.notes },
            Err(_) => {
                let _ = fs::rename(&path, dir.join(format!("{FILE_NAME}.bad")));
                Self::default()
            }
        }
    }

    pub fn save(&self, dir: &Path) -> AppResult<()> {
        let file = NotesFile {
            version: 1,
            notes: self.notes.clone(),
        };
        let json = serde_json::to_vec_pretty(&file)?;
        write_atomic(&dir.join(FILE_NAME), &json)
    }

    pub fn get(&self, id: &str) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.notes.len();
        self.notes.retain(|n| n.id != id);
        self.notes.len() != before
    }

    /// Notes matching every word of `query` (case-insensitive), newest first.
    /// An empty query lists all notes.
    pub fn search(&self, query: &str) -> Vec<NoteSummary> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits: Vec<&Note> = self
            .notes
            .iter()
            .filter(|n| {
                let hay = format!("{} {}", n.text, folder_name(&n.path)).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .collect();
        hits.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        hits.into_iter().map(summarize).collect()
    }
}

/// Last folder name of a path, for display.
pub fn folder_name(path: &str) -> &str {
    path.trim_end_matches('\\')
        .rsplit('\\')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{}…", cut.trim_end())
    }
}

pub fn summarize(n: &Note) -> NoteSummary {
    let mut lines = n.text.lines().map(str::trim).filter(|l| !l.is_empty());
    let title = lines.next().unwrap_or("").to_string();
    let rest: Vec<&str> = lines.collect();
    NoteSummary {
        id: n.id.clone(),
        kind: n.kind,
        path: n.path.clone(),
        title: truncate_chars(&title, 80),
        snippet: truncate_chars(&rest.join(" "), 140),
        colour: n.colour,
        open: n.open,
        updated: n.updated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, text: &str, updated: u64) -> Note {
        Note {
            id: id.into(),
            text: text.into(),
            updated,
            ..Note::default()
        }
    }

    #[test]
    fn missing_file_gives_empty_store() {
        let dir = tempfile::tempdir().unwrap();
        assert!(NoteStore::load(dir.path()).notes.is_empty());
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = NoteStore::default();
        let mut n = note("a1", "Hello\nWorld", 5);
        n.html = "<b>Hello</b><div>World</div>".into();
        n.colour = 3;
        n.x = -1200;
        n.placed = true;
        s.notes.push(n.clone());
        s.save(dir.path()).unwrap();
        let loaded = NoteStore::load(dir.path());
        assert_eq!(loaded.notes, vec![n]);
        assert!(!dir.path().join("notes.tmp").exists());
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE_NAME), b"{ nope").unwrap();
        assert!(NoteStore::load(dir.path()).notes.is_empty());
        assert!(dir.path().join("notes.json.bad").exists());
    }

    #[test]
    fn old_files_with_missing_fields_still_load() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(FILE_NAME),
            br#"{"notes":[{"id":"x","text":"hi"}]}"#,
        )
        .unwrap();
        let s = NoteStore::load(dir.path());
        assert_eq!(s.notes.len(), 1);
        assert!(s.notes[0].open);
        assert_eq!(s.notes[0].width, DEFAULT_WIDTH);
    }

    #[test]
    fn search_matches_all_words_case_insensitively() {
        let mut s = NoteStore::default();
        s.notes
            .push(note("1", "Talk to Prof. Bhoyar\nresearch paper", 1));
        s.notes.push(note("2", "Buy milk", 2));
        assert_eq!(s.search("RESEARCH bhoyar").len(), 1);
        assert_eq!(s.search("research milk").len(), 0);
        assert_eq!(s.search("").len(), 2);
        assert_eq!(s.search("   ").len(), 2);
    }

    #[test]
    fn search_lists_newest_first_and_also_matches_folder_name() {
        let mut s = NoteStore::default();
        s.notes.push(note("old", "first", 1));
        let mut f = note("new", "second", 9);
        f.kind = NoteKind::Folder;
        f.path = r"D:\Projects\Alpha".into();
        s.notes.push(f);
        let all = s.search("");
        assert_eq!(all[0].id, "new");
        assert_eq!(s.search("alpha").len(), 1);
    }

    #[test]
    fn summary_splits_title_and_snippet() {
        let n = note("1", "Title line\n\n  second  \nthird", 1);
        let s = summarize(&n);
        assert_eq!(s.title, "Title line");
        assert_eq!(s.snippet, "second third");
    }

    #[test]
    fn long_titles_are_cut() {
        let n = note("1", &"é".repeat(200), 1);
        let s = summarize(&n);
        assert!(s.title.ends_with('…'));
        assert_eq!(s.title.chars().count(), 81);
    }

    #[test]
    fn remove_and_get() {
        let mut s = NoteStore::default();
        s.notes.push(note("1", "a", 1));
        assert!(s.get("1").is_some());
        assert!(s.remove("1"));
        assert!(!s.remove("1"));
        assert!(s.get("1").is_none());
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name(r"C:\Users\Prof\Docs"), "Docs");
        assert_eq!(folder_name(r"D:\"), r"D:");
        assert_eq!(folder_name(""), "");
    }
}
