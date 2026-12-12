//! Creating and showing the app's windows. No window has a taskbar button.

use crate::cli::NoteTarget;
use crate::error::AppResult;
use crate::state::AppState;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

pub const MAIN: &str = "main";
pub const ABOUT: &str = "about";

/// Shows the "Notes list" main window (created hidden at start-up).
pub fn show_main(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window(MAIN) {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
    }
    Ok(())
}

pub fn show_about(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window(ABOUT) {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    WebviewWindowBuilder::new(app, ABOUT, WebviewUrl::App("about.html".into()))
        .title("About Memory Notes")
        .inner_size(440.0, 620.0)
        .min_inner_size(400.0, 580.0)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .center()
        .visible(false)
        .build()?;
    Ok(())
}

/// Opens a new note window. Phase 1: a simple note that shows where it belongs;
/// the full note design, saving and placement come in the next phases.
pub fn new_note(app: &AppHandle, target: NoteTarget) -> AppResult<()> {
    let n = app
        .state::<AppState>()
        .note_counter
        .fetch_add(1, Ordering::Relaxed)
        + 1;
    let (kind, path) = match &target {
        NoteTarget::Desktop => ("desktop", String::new()),
        NoteTarget::Folder(p) => ("folder", p.clone()),
    };
    let url = format!("note.html?kind={kind}&path={}", encode(&path));
    WebviewWindowBuilder::new(app, format!("note-{n}"), WebviewUrl::App(url.into()))
        .title("Memory Note")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .inner_size(320.0, 320.0)
        .min_inner_size(220.0, 180.0)
        .skip_taskbar(true)
        .center()
        .visible(false)
        .build()?;
    Ok(())
}

/// Percent-encodes text for a URL query value.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn encodes_windows_paths() {
        assert_eq!(encode(r"C:\My Files\ä"), "C%3A%5CMy%20Files%5C%C3%A4");
        assert_eq!(encode("abc-_.~"), "abc-_.~");
    }
}
