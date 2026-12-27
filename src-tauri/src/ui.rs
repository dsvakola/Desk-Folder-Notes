//! Creating and showing the app's windows. No window has a taskbar button.

use crate::cli::NoteTarget;
use crate::error::{AppError, AppResult};
use crate::explorer;
use crate::geometry::{Rect, cascade_in, fit_on_screen};
use crate::notes::{
    COLOUR_COUNT, DEFAULT_HEIGHT, DEFAULT_WIDTH, Note, NoteKind, NoteStore, now_ms,
};
use crate::paths;
use crate::state::AppState;
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindowBuilder,
};

pub const MAIN: &str = "main";
pub const ABOUT: &str = "about";
pub const HELP: &str = "help";
/// Tells the notes list that notes were added, removed or changed. Only the list needs to
/// know: the note windows and panes that are affected are told themselves. (Telling every
/// window about every pause in typing kept all of them busy.)
pub fn tell_list(app: &AppHandle) {
    let _ = app.emit_to(MAIN, "notes-changed", ());
}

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
/// Not on the window thread: building a window there can deadlock on Windows.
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
    if let NoteTarget::Folder(path) = target {
        return new_folder_note(app, &path);
    }
    // Everything about the screens is asked before the notes are locked: the answers come from
    // the window thread, which may itself be waiting for the notes. Then neither would go on.
    let (near_note, open_here) = state.read_notes(|s| {
        (
            near.as_deref()
                .and_then(|id| s.get(id))
                .filter(|n| n.placed)
                .cloned(),
            s.notes.iter().filter(|n| n.open).count(),
        )
    })?;
    let areas = work_areas(app);
    let primary = areas.first().copied().unwrap_or(Rect::new(0, 0, 1280, 720));
    let scale = scale_at(
        app,
        near_note
            .as_ref()
            .map_or(primary, |n| Rect::new(n.x, n.y, 1, 1)),
    );
    let (w, h) = (DEFAULT_WIDTH, DEFAULT_HEIGHT);
    let (pw, ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
    let step = (CASCADE * scale).round() as i32;
    let wanted = match &near_note {
        Some(n) => Rect::new(n.x + step, n.y + step, pw, ph),
        None => cascade_in(primary, pw, ph, open_here, step),
    };
    let fitted = fit_on_screen(wanted, &areas);
    let now = now_ms();
    let note = Note {
        id: state.next_note_id(),
        kind: NoteKind::Desktop,
        colour: near_note.map_or(0, |n| n.colour),
        x: fitted.x,
        y: fitted.y,
        width: w,
        height: h,
        placed: true,
        created: now,
        updated: now,
        ..Note::default()
    };
    state.edit_notes(|s| s.notes.push(note.clone()))?;
    state.save_soon();
    build_note_window(app, &note, Opened::ByUser)?;
    tell_list(app);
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
    let note = insert_strip(app, folder, after, colour)?;
    strip_added(app, &note);
    Ok(note)
}

/// Puts a new strip among the notes (in memory only).
fn insert_strip(
    app: &AppHandle,
    folder: &str,
    after: Option<&str>,
    colour: Option<u8>,
) -> AppResult<Note> {
    let state = app.state::<AppState>();
    let key = paths::key(folder);
    let now = now_ms();
    let id = state.next_note_id();
    state.edit_notes(|s| {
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
    })
}

/// Brings a new strip on screen, and to disk.
fn strip_added(app: &AppHandle, note: &Note) {
    app.state::<AppState>().save_soon();
    explorer::strips_changed(&note.path, None);
    explorer::sync_async();
    tell_list(app);
    crate::autosave::auto(app);
}

/// A new note for an Explorer folder (from the right-click menu): a new strip in that
/// folder's pane, ready to type in.
fn new_folder_note(app: &AppHandle, folder: &str) -> AppResult<()> {
    let note = insert_strip(app, folder, None, None)?;
    // Asked for before the pane is brought up, so that whoever shows it also gives it the
    // keyboard.
    explorer::focus_note(&note);
    strip_added(app, &note);
    // The menu can be quicker than the watcher, which may not know this window yet.
    explorer::look_now();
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
    let label = note_label(id);
    if let Some(w) = app.get_webview_window(&label) {
        w.unminimize()?;
        w.show()?;
        explorer::give_keyboard(app, &label, w.hwnd()?.0 as isize);
        app.emit_to(&label, "note-focus", ())?;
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
    state.save_soon();
    build_note_window(app, &note, Opened::ByUser)?;
    tell_list(app);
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
        if let Err(e) = build_note_window(app, &n, Opened::AtStart) {
            eprintln!("Could not restore a note: {e}");
        }
    }
}

/// Has the open desktop notes show their text and colour as saved (a restored backup can
/// hold newer ones).
pub fn reload_open_notes(app: &AppHandle) {
    let notes: Vec<Note> = app
        .state::<AppState>()
        .read_notes(|s| {
            s.notes
                .iter()
                .filter(|n| n.open && n.kind == NoteKind::Desktop && n.deleted == 0)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    for n in notes {
        let _ = app.emit_to(note_label(&n.id), "note-changed", &n);
    }
}

/// Why a note's window opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// The user asked for the note: it comes to the front, ready to type in.
    ByUser,
    /// The program has just started: the note takes its place on the desktop, and the keyboard
    /// and the front stay with whatever the user is doing.
    AtStart,
}

/// Builds the (initially hidden) window for a note at its saved size and place.
/// The note page reveals the window once it has painted.
pub fn build_note_window(app: &AppHandle, note: &Note, opened: Opened) -> AppResult<()> {
    let by_user = opened == Opened::ByUser;
    let mut url = format!("note.html?id={}", encode(&note.id));
    if !by_user {
        url.push_str("&quiet=1");
    }
    let win = WebviewWindowBuilder::new(app, note_label(&note.id), WebviewUrl::App(url.into()))
        .title("Desk & Folder Notes")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .inner_size(note.width, note.height)
        .min_inner_size(220.0, 180.0)
        .skip_taskbar(true)
        .focused(by_user)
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
    app.state::<AppState>().edit_notes(|s| {
        if let Some(n) = s.get_mut(id) {
            n.open = false;
        }
    })?;
    note_gone(app, id)
}

/// Moves a note to Recently deleted and closes its window.
pub fn delete_note(app: &AppHandle, id: &str) -> AppResult<()> {
    record_geometry(app, &note_label(id));
    let folder = app.state::<AppState>().edit_notes(|s| {
        s.trash(id, now_ms());
        folder_of(s, id)
    })?;
    if let Some(path) = folder {
        explorer::strips_changed(&path, None);
    }
    explorer::sync_async();
    note_gone(app, id)
}

/// Closes the window of a note that has been closed or deleted.
fn note_gone(app: &AppHandle, id: &str) -> AppResult<()> {
    app.state::<AppState>().save_soon();
    tell_list(app);
    if let Some(w) = app.get_webview_window(&note_label(id)) {
        w.destroy()?;
    }
    Ok(())
}

/// The folder of a folder note (None for a desktop note).
pub fn folder_of(store: &NoteStore, id: &str) -> Option<String> {
    store
        .get(id)
        .filter(|n| n.kind == NoteKind::Folder)
        .map(|n| n.path.clone())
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
