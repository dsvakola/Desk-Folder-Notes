//! Creating and showing the app's windows. No window has a taskbar button.

use crate::cli::NoteTarget;
use crate::error::{AppError, AppResult};
use crate::explorer;
use crate::geometry::{Rect, cascade_in, fit_on_screen};
use crate::notes::{COLOUR_COUNT, DEFAULT_HEIGHT, DEFAULT_WIDTH, Note, NoteKind, now_ms};
use crate::paths;
use crate::state::AppState;
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindowBuilder,
};

pub const MAIN: &str = "main";
pub const ABOUT: &str = "about";
pub const HELP: &str = "help";
/// Event sent to every window when notes are added, removed or changed.
pub const NOTES_CHANGED: &str = "notes-changed";

/// Shows the "Notes list" window. It is built the first time it is wanted, not at start-up,
/// so the tray icon appears sooner when Windows starts.
pub fn show_main(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window(MAIN) {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    // Building a window on the calling thread can deadlock on Windows: use a worker.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The page shows the window itself once it has painted.
        let built = WebviewWindowBuilder::new(&app, MAIN, WebviewUrl::App("index.html".into()))
            .title("Desk & Folder Notes")
            .inner_size(540.0, 680.0)
            .min_inner_size(420.0, 520.0)
            .skip_taskbar(true)
            .center()
            .visible(false)
            .build();
        if let Err(e) = built {
            eprintln!("Could not open the notes list: {e}");
        }
    });
    Ok(())
}

/// Shows the Help window (built when first wanted).
pub fn show_help(app: &AppHandle) -> AppResult<()> {
    if let Some(w) = app.get_webview_window(HELP) {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    WebviewWindowBuilder::new(app, HELP, WebviewUrl::App("help.html".into()))
        .title("Desk & Folder Notes Help")
        .inner_size(720.0, 640.0)
        .min_inner_size(480.0, 400.0)
        .skip_taskbar(true)
        .center()
        .visible(false)
        .build()?;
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
        .title("About Desk & Folder Notes")
        .inner_size(540.0, 620.0)
        .min_inner_size(500.0, 380.0)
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

const NOTE_PREFIX: &str = "note-";
/// Gap between a note and the one made from its + button, in logical pixels.
const CASCADE: f64 = 28.0;

pub fn note_label(id: &str) -> String {
    format!("{NOTE_PREFIX}{id}")
}

/// The note id behind a window label, if it is a note window.
pub fn note_id(label: &str) -> Option<&str> {
    label.strip_prefix(NOTE_PREFIX)
}

fn rect_of(m: &Monitor) -> Rect {
    let a = m.work_area();
    Rect::new(
        a.position.x,
        a.position.y,
        a.size.width as i32,
        a.size.height as i32,
    )
}

/// Usable screen areas (taskbar excluded), primary monitor first.
fn work_areas(app: &AppHandle) -> Vec<Rect> {
    let mut areas = Vec::new();
    if let Ok(Some(p)) = app.primary_monitor() {
        areas.push(rect_of(&p));
    }
    if let Ok(all) = app.available_monitors() {
        for m in all {
            let r = rect_of(&m);
            if !areas.contains(&r) {
                areas.push(r);
            }
        }
    }
    areas
}

/// Scale factor (96 dpi = 1.0) of the monitor that holds most of `r`.
fn scale_at(app: &AppHandle, r: Rect) -> f64 {
    let mut best: Option<(i64, f64)> = None;
    if let Ok(all) = app.available_monitors() {
        for m in all {
            let o = r.overlap(&rect_of(&m));
            if o > 0 && best.is_none_or(|(b, _)| o > b) {
                best = Some((o, m.scale_factor()));
            }
        }
    }
    best.map(|(_, s)| s)
        .or_else(|| {
            app.primary_monitor()
                .ok()
                .flatten()
                .map(|m| m.scale_factor())
        })
        .unwrap_or(1.0)
}

/// Creates a note, opens it and tells the notes list.
pub fn new_note(app: &AppHandle, target: NoteTarget, near: Option<String>) -> AppResult<()> {
    let state = app.state::<AppState>();
    let (kind, path) = match target {
        NoteTarget::Desktop => (NoteKind::Desktop, String::new()),
        NoteTarget::Folder(p) => (NoteKind::Folder, p),
    };
    if kind == NoteKind::Folder {
        return new_folder_note(app, path);
    }
    let areas = work_areas(app);
    let now = now_ms();
    let id = state.next_note_id();
    let note = state.edit_notes(|store| {
        let near_note = near
            .as_deref()
            .and_then(|id| store.get(id))
            .filter(|n| n.placed);
        let (w, h) = (DEFAULT_WIDTH, DEFAULT_HEIGHT);
        let probe = near_note.map(|n| Rect::new(n.x, n.y, 1, 1));
        let scale = probe.map(|r| scale_at(app, r)).unwrap_or(1.0);
        let (pw, ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
        let step = (CASCADE * scale).round() as i32;
        let wanted = match near_note {
            Some(n) => Rect::new(n.x + step, n.y + step, pw, ph),
            None => {
                let primary = areas.first().copied().unwrap_or(Rect::new(0, 0, 1280, 720));
                let s = scale_at(app, primary);
                let (pw, ph) = ((w * s).round() as i32, (h * s).round() as i32);
                let open_here = store.notes.iter().filter(|n| n.open).count();
                cascade_in(primary, pw, ph, open_here, (CASCADE * s).round() as i32)
            }
        };
        let fitted = fit_on_screen(wanted, &areas);
        let note = Note {
            id,
            kind,
            path,
            colour: near_note.map(|n| n.colour).unwrap_or(0),
            x: fitted.x,
            y: fitted.y,
            width: w,
            height: h,
            placed: true,
            created: now,
            updated: now,
            ..Note::default()
        };
        store.notes.push(note.clone());
        note
    })?;
    build_note_window(app, &note)?;
    state.flush_notes();
    let _ = app.emit(NOTES_CHANGED, ());
    crate::autosave::auto(app);
    Ok(())
}

/// Adds a strip to the notes pane of a folder: after strip `after` if given, otherwise at the
/// bottom, in `colour` or the colour that follows its neighbour's.
pub fn add_strip(
    app: &AppHandle,
    folder: &str,
    after: Option<&str>,
    colour: Option<u8>,
) -> AppResult<Note> {
    let state = app.state::<AppState>();
    let key = paths::key(folder);
    let now = now_ms();
    let id = state.next_note_id();
    let note = state.edit_notes(|s| {
        let strips = s.folder_strips(&key);
        let neighbour = after
            .and_then(|a| strips.iter().find(|n| n.id == a))
            .or(strips.last())
            .copied();
        let colour = colour
            .filter(|c| *c < COLOUR_COUNT)
            .unwrap_or_else(|| neighbour.map_or(0, |n| (n.colour + 1) % COLOUR_COUNT));
        let path = strips
            .first()
            .map_or_else(|| folder.to_string(), |n| n.path.clone());
        let note = Note {
            id,
            kind: NoteKind::Folder,
            path,
            colour,
            order: s.next_order(&key, after),
            created: now,
            updated: now,
            ..Note::default()
        };
        s.notes.push(note.clone());
        note
    })?;
    state.flush_notes();
    explorer::sync_async();
    let _ = app.emit(NOTES_CHANGED, ());
    crate::autosave::auto(app);
    Ok(note)
}

/// A new note for an Explorer folder (from the right-click menu): a new strip in that
/// folder's pane, ready to type in.
fn new_folder_note(app: &AppHandle, path: String) -> AppResult<()> {
    // The menu can arrive before the watcher has noticed the window.
    explorer::refresh_now();
    let note = add_strip(app, &path, None, None)?;
    explorer::focus_note(&note.id);
    Ok(())
}

/// Shows a note: focuses its window, or opens it again if it was closed with X.
pub fn open_note(app: &AppHandle, id: &str) -> AppResult<()> {
    let folder = app.state::<AppState>().read_notes(|s| {
        s.get(id)
            .filter(|n| n.kind == NoteKind::Folder)
            .map(|n| n.path.clone())
    })?;
    if let Some(path) = folder {
        // A folder note lives in its folder's pane: open the folder.
        if !explorer::is_open(&path) {
            explorer::open_folder(&path);
        }
        return Ok(());
    }
    if let Some(w) = app.get_webview_window(&note_label(id)) {
        w.unminimize()?;
        w.show()?;
        w.set_focus()?;
        return Ok(());
    }
    let state = app.state::<AppState>();
    let note = state
        .edit_notes(|s| {
            s.get_mut(id).map(|n| {
                n.open = true;
                n.clone()
            })
        })?
        .ok_or_else(|| AppError::Other("That note no longer exists.".into()))?;
    build_note_window(app, &note)?;
    state.flush_notes();
    let _ = app.emit(NOTES_CHANGED, ());
    Ok(())
}

/// Opens every desktop note that was on screen last time.
pub fn restore_notes(app: &AppHandle) {
    let state = app.state::<AppState>();
    let notes: Vec<Note> = state
        .read_notes(|s| {
            s.notes
                .iter()
                .filter(|n| n.open && n.kind == NoteKind::Desktop)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for n in notes {
        if let Err(e) = build_note_window(app, &n) {
            eprintln!("Could not restore a note: {e}");
        }
    }
}

/// Builds the (initially hidden) window for a note at its saved size and place.
/// The note page reveals the window once it has painted.
pub fn build_note_window(app: &AppHandle, note: &Note) -> AppResult<()> {
    let url = format!("note.html?id={}", encode(&note.id));
    let win = WebviewWindowBuilder::new(app, note_label(&note.id), WebviewUrl::App(url.into()))
        .title("Desk & Folder Notes")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .inner_size(note.width, note.height)
        .min_inner_size(220.0, 180.0)
        .skip_taskbar(true)
        .visible(false)
        .build()?;
    if note.placed {
        let areas = work_areas(app);
        let probe = Rect::new(note.x, note.y, 1, 1);
        let scale = scale_at(app, probe);
        let (w, h) = (
            (note.width * scale).round() as i32,
            (note.height * scale).round() as i32,
        );
        let r = fit_on_screen(Rect::new(note.x, note.y, w, h), &areas);
        win.set_position(PhysicalPosition::new(r.x, r.y))?;
        win.set_size(PhysicalSize::new(r.w.max(1) as u32, r.h.max(1) as u32))?;
    } else {
        win.center()?;
    }
    Ok(())
}

/// Remembers where a note window is and how big, so it comes back the same.
pub fn record_geometry(app: &AppHandle, label: &str) {
    let Some(id) = note_id(label) else { return };
    let Some(win) = app.get_webview_window(label) else {
        return;
    };
    if win.is_minimized().unwrap_or(true) {
        return;
    }
    let (Ok(pos), Ok(size), Ok(scale)) =
        (win.outer_position(), win.inner_size(), win.scale_factor())
    else {
        return;
    };
    if scale <= 0.0 || size.width == 0 {
        return;
    }
    let state = app.state::<AppState>();
    let _ = state.edit_notes(|s| {
        if let Some(n) = s.get_mut(id) {
            n.x = pos.x;
            n.y = pos.y;
            n.width = (f64::from(size.width) / scale).round();
            n.height = (f64::from(size.height) / scale).round();
            n.placed = true;
        }
    });
}

/// Closes a note's window; the note stays saved and listed.
pub fn close_note(app: &AppHandle, id: &str) -> AppResult<()> {
    record_geometry(app, &note_label(id));
    let state = app.state::<AppState>();
    state.edit_notes(|s| {
        if let Some(n) = s.get_mut(id) {
            n.open = false;
        }
    })?;
    if let Some(w) = app.get_webview_window(&note_label(id)) {
        w.destroy()?;
    }
    state.flush_notes();
    explorer::sync_async();
    let _ = app.emit(NOTES_CHANGED, ());
    Ok(())
}

/// Moves a note to Recently deleted and closes its window.
pub fn delete_note(app: &AppHandle, id: &str) -> AppResult<()> {
    let state = app.state::<AppState>();
    record_geometry(app, &note_label(id));
    state.edit_notes(|s| s.trash(id, now_ms()))?;
    if let Some(w) = app.get_webview_window(&note_label(id)) {
        w.destroy()?;
    }
    state.flush_notes();
    explorer::sync_async();
    let _ = app.emit(NOTES_CHANGED, ());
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
    use super::{encode, note_id, note_label};

    #[test]
    fn encodes_windows_paths() {
        assert_eq!(encode(r"C:\My Files\ä"), "C%3A%5CMy%20Files%5C%C3%A4");
        assert_eq!(encode("abc-_.~"), "abc-_.~");
    }

    #[test]
    fn labels_round_trip() {
        assert_eq!(note_id(&note_label("19b2c")), Some("19b2c"));
        assert_eq!(note_id("main"), None);
    }
}
