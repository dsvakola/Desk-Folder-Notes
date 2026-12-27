//! Commands called from the UI through `api.ts`.

use crate::autosave::{self, BackupInfo};
use crate::backup;
use crate::cli::NoteTarget;
use crate::context_menu;
use crate::error::{AppError, AppResult};
use crate::explorer::{self, PaneFolder};
use crate::foreground;
use crate::notes::{COLOUR_COUNT, Note, NoteSummary, now_ms};
use crate::settings::{self, Settings};
use crate::state::AppState;
use crate::{tray, ui};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Webview, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

pub const WEBSITE: &str = "https://vsa.edu.in/software/";
pub const EMAIL: &str = "softinquiry@vsa.edu.in";
/// Largest note text accepted (1 MiB).
const MAX_NOTE_BYTES: usize = 1024 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub developers: String,
    pub website: String,
    pub email: String,
    pub license: String,
}

#[tauri::command]
pub fn get_app_info(app: AppHandle) -> AppInfo {
    let info = app.package_info();
    AppInfo {
        name: "Desk & Folder Notes".into(),
        version: info.version.to_string(),
        publisher: "Vidyasagar Academy".into(),
        developers: "Prof. Dattaraj S. Vidyasagar & Prof. Yash D. Vidyasagar".into(),
        website: WEBSITE.into(),
        email: EMAIL.into(),
        license: "Freeware, all rights reserved".into(),
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings()
}

// Which commands are async matters here. A plain command runs on the thread that runs every
// window, so all of them stand still until it returns: it must be quick and never touch the
// disk. An async command runs beside it. Commands that build windows must be async, as
// building one on the window thread deadlocks on Windows.

#[tauri::command]
pub async fn set_context_menu(app: AppHandle, enabled: bool) -> AppResult<Settings> {
    apply_context_menu(&app, enabled)
}

#[tauri::command]
pub async fn set_autostart(app: AppHandle, enabled: bool) -> AppResult<Settings> {
    apply_autostart(&app, enabled)
}

#[tauri::command]
pub async fn new_note(
    app: AppHandle,
    folder: Option<String>,
    near: Option<String>,
) -> AppResult<()> {
    let target = match folder {
        Some(p) if !p.trim().is_empty() => NoteTarget::Folder(p),
        _ => NoteTarget::Desktop,
    };
    ui::new_note(&app, target, near)
}

#[tauri::command]
pub async fn open_note(app: AppHandle, id: String) -> AppResult<()> {
    ui::open_note(&app, &id)
}

/// Adds a strip to a folder pane, after strip `after` when given.
#[tauri::command]
pub fn add_strip(
    app: AppHandle,
    path: String,
    after: Option<String>,
    colour: Option<u8>,
) -> AppResult<Note> {
    ui::add_strip(&app, &path, after.as_deref(), colour)
}

/// Puts the keyboard into the page of a window that is in front.
fn focus_page(window: &WebviewWindow) -> AppResult<()> {
    let page: &Webview = window.as_ref();
    page.set_focus()?;
    Ok(())
}

/// Shows the calling note's window for the first time, its page being drawn. With `focus` it
/// comes to the front, ready to type in. Without, it takes its place on the desktop, and the
/// keyboard and the front stay with whatever the user is doing.
#[tauri::command]
pub fn reveal_note(window: WebviewWindow, focus: bool) -> AppResult<()> {
    if focus {
        window.show()?;
        foreground::bring_forward(window.hwnd()?);
        focus_page(&window)
    } else {
        foreground::place_above_desktop(window.hwnd()?, true);
        Ok(())
    }
}

/// Gives the calling window the keyboard, unless the user has gone on to another program.
#[tauri::command]
pub fn take_focus(window: WebviewWindow) -> AppResult<()> {
    if foreground::may_take_keyboard() {
        foreground::bring_forward(window.hwnd()?);
        focus_page(&window)?;
    }
    Ok(())
}

/// Sends a desktop note behind every other window but just above the desktop icons,
/// so it stays on the desktop.
#[tauri::command]
pub fn note_to_back(window: WebviewWindow) -> AppResult<()> {
    foreground::place_above_desktop(window.hwnd()?, false);
    Ok(())
}

/// A pane's page has loaded. Returns the folder it has to show (none for the pane that is
/// kept ready for the next window).
#[tauri::command]
pub fn pane_ready(window: WebviewWindow) -> PaneFolder {
    explorer::pane_ready(window.label())
}

/// A pane's page has drawn the notes of `path`. The pane gets their height, so that it covers
/// no more of the desktop than they do. `caret` is the new note that is ready for the keyboard.
#[tauri::command]
pub fn pane_drawn(window: WebviewWindow, path: String, height: f64, caret: Option<String>) {
    explorer::pane_drawn(window.label(), &path, height, caret);
}

#[tauri::command]
pub fn close_note(app: AppHandle, id: String) -> AppResult<()> {
    ui::close_note(&app, &id)
}

#[tauri::command]
pub fn delete_note(app: AppHandle, id: String) -> AppResult<()> {
    ui::delete_note(&app, &id)
}

#[tauri::command]
pub fn get_note(app: AppHandle, id: String) -> AppResult<Note> {
    app.state::<AppState>()
        .read_notes(|s| s.get(&id).cloned())?
        .ok_or_else(|| AppError::Other("That note no longer exists.".into()))
}

/// Removes a note without text for good: Recently deleted is for notes worth keeping.
#[tauri::command]
pub fn drop_empty_note(app: AppHandle, id: String) -> AppResult<()> {
    let folder = app.state::<AppState>().edit_notes(|s| {
        let empty = s.get(&id).is_some_and(|n| n.text.trim().is_empty());
        let folder = ui::folder_of(s, &id).filter(|_| empty);
        if empty {
            s.remove(&id);
        }
        folder
    })?;
    if let Some(path) = folder {
        explorer::strips_changed(&path, None);
        explorer::sync_async();
    }
    ui::tell_list(&app);
    Ok(())
}

/// Saves a note's text. `html` is the formatted text, `text` the plain text.
/// Not async: two saves that follow each other closely must not overtake one another.
#[tauri::command]
pub fn save_note_content(
    window: WebviewWindow,
    id: String,
    html: String,
    text: String,
) -> AppResult<()> {
    if html.len() > MAX_NOTE_BYTES || text.len() > MAX_NOTE_BYTES {
        return Err(AppError::Other("This note is too long to save.".into()));
    }
    let state = window.state::<AppState>();
    let same = state.read_notes(|s| s.get(&id).is_none_or(|n| n.html == html && n.text == text))?;
    if same {
        return Ok(());
    }
    change_note(&window, &id, |n| {
        n.html = html;
        n.text = text;
    })
}

#[tauri::command]
pub fn set_note_colour(window: WebviewWindow, id: String, colour: u8) -> AppResult<()> {
    if colour >= COLOUR_COUNT {
        return Err(AppError::Other("Unknown note colour.".into()));
    }
    change_note(&window, &id, |n| n.colour = colour)
}

/// Changes a note on behalf of `window`, and tells whoever else shows it.
fn change_note(window: &WebviewWindow, id: &str, f: impl FnOnce(&mut Note)) -> AppResult<()> {
    let folder = window.state::<AppState>().edit_notes(|s| {
        if let Some(n) = s.get_mut(id) {
            f(n);
            n.updated = now_ms();
        }
        ui::folder_of(s, id)
    })?;
    if let Some(path) = folder {
        // The same folder can be open in a second Explorer window.
        explorer::strips_changed(&path, Some(window.label()));
    }
    ui::tell_list(window.app_handle());
    Ok(())
}

/// The notes list, newest first; `query` keeps only notes containing all its words.
/// With `deleted` it lists Recently deleted instead.
#[tauri::command]
pub fn list_notes(
    app: AppHandle,
    query: Option<String>,
    deleted: Option<bool>,
) -> AppResult<Vec<NoteSummary>> {
    let q = query.unwrap_or_default();
    let d = deleted.unwrap_or(false);
    app.state::<AppState>().read_notes(|s| s.search(&q, d))
}

/// Brings a note back from Recently deleted.
#[tauri::command]
pub fn restore_note(app: AppHandle, id: String) -> AppResult<()> {
    let folder = app.state::<AppState>().edit_notes(|s| {
        s.restore(&id, now_ms());
        ui::folder_of(s, &id)
    })?;
    if let Some(path) = folder {
        explorer::strips_changed(&path, None);
        explorer::sync_async();
    }
    ui::tell_list(&app);
    Ok(())
}

/// Removes one note from Recently deleted for good.
#[tauri::command]
pub fn purge_note(app: AppHandle, id: String) -> AppResult<()> {
    app.state::<AppState>().edit_notes(|s| {
        if s.get(&id).is_some_and(|n| n.deleted != 0) {
            s.remove(&id);
        }
    })?;
    ui::tell_list(&app);
    Ok(())
}

/// Removes everything in Recently deleted for good.
#[tauri::command]
pub fn empty_trash(app: AppHandle) -> AppResult<()> {
    app.state::<AppState>().edit_notes(|s| s.empty_trash())?;
    ui::tell_list(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_about(app: AppHandle) -> AppResult<()> {
    ui::show_about(&app)
}

#[tauri::command]
pub async fn open_help(app: AppHandle) -> AppResult<()> {
    ui::show_help(&app)
}

#[tauri::command]
pub async fn get_backup_info(app: AppHandle) -> BackupInfo {
    autosave::info(&app)
}

#[tauri::command]
pub async fn set_backup_enabled(app: AppHandle, enabled: bool) -> AppResult<BackupInfo> {
    update_settings(&app, |s| s.backup_enabled = enabled)?;
    if enabled {
        autosave::auto(&app);
    }
    let _ = app.emit(autosave::BACKUP_CHANGED, ());
    Ok(autosave::info(&app))
}

/// Lets the user pick the backup folder; a cancelled dialog changes nothing.
#[tauri::command]
pub async fn choose_backup_folder(app: AppHandle) -> AppResult<BackupInfo> {
    let start = backup::effective_dir(&app.state::<AppState>().settings().backup_path);
    let mut dlg = app.dialog().file().set_title("Choose the backup folder");
    if start.is_dir() {
        dlg = dlg.set_directory(&start);
    }
    if let Some(picked) = dlg.blocking_pick_folder() {
        let dir = picked
            .into_path()
            .map_err(|_| AppError::Other("That folder cannot be used.".into()))?;
        backup::check_writable(&dir)?;
        let text = dir.display().to_string();
        update_settings(&app, |s| s.backup_path = text)?;
        autosave::auto(&app);
    }
    Ok(autosave::info(&app))
}

/// Goes back to the default backup folder (Documents\Desk and Folder Notes Backup).
#[tauri::command]
pub async fn reset_backup_folder(app: AppHandle) -> AppResult<BackupInfo> {
    update_settings(&app, |s| s.backup_path.clear())?;
    autosave::auto(&app);
    Ok(autosave::info(&app))
}

#[tauri::command]
pub async fn backup_now(app: AppHandle) -> AppResult<BackupInfo> {
    autosave::run_now(&app)?;
    Ok(autosave::info(&app))
}

/// Brings back notes from a backup file: notes that are missing, and notes the backup
/// holds in a newer version. Returns how many notes were added or updated.
#[tauri::command]
pub async fn restore_backup(app: AppHandle) -> AppResult<usize> {
    let start = backup::effective_dir(&app.state::<AppState>().settings().backup_path);
    let mut dlg = app
        .dialog()
        .file()
        .set_title("Choose a backup to restore")
        .add_filter("Desk & Folder Notes backup", &["json"]);
    if start.is_dir() {
        dlg = dlg.set_directory(&start);
    }
    let Some(picked) = dlg.blocking_pick_file() else {
        return Ok(0);
    };
    let path = picked
        .into_path()
        .map_err(|_| AppError::Other("That file cannot be used.".into()))?;
    let theirs = backup::read(&path)?;
    // Keep what is there today safe before it is changed.
    let _ = autosave::run_now(&app);
    let state = app.state::<AppState>();
    let n = state.edit_notes(|s| backup::merge(s, theirs))?;
    state.flush_notes();
    // Whatever is on screen shows the notes as they are now.
    ui::reload_open_notes(&app);
    explorer::all_strips_changed();
    explorer::sync_async();
    ui::tell_list(&app);
    Ok(n)
}

#[tauri::command]
pub fn show_notes_list(app: AppHandle) -> AppResult<()> {
    ui::show_main(&app)
}

/// Opens only the academy website or a mail to the academy; nothing else.
#[tauri::command]
pub fn open_link(app: AppHandle, kind: String) -> AppResult<()> {
    let url = match kind.as_str() {
        "website" => WEBSITE.to_string(),
        "email" => format!("mailto:{EMAIL}"),
        _ => return Err(AppError::Other("Unknown link.".into())),
    };
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| AppError::Other(format!("Could not open the link: {e}")))
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.exit(0);
}

fn update_settings(app: &AppHandle, f: impl FnOnce(&mut Settings)) -> AppResult<Settings> {
    let state = app.state::<AppState>();
    let updated = {
        let mut g = state
            .settings
            .lock()
            .map_err(|_| AppError::Other("Settings are busy; please try again.".into()))?;
        f(&mut g);
        g.clone()
    };
    settings::save(&state.data_dir, &updated)?;
    tray::sync_checks(app);
    let _ = app.emit("settings-changed", &updated);
    Ok(updated)
}

/// Reaches the registry, or the disk: not for the window thread.
pub fn apply_context_menu(app: &AppHandle, enabled: bool) -> AppResult<Settings> {
    context_menu::apply(enabled)?;
    update_settings(app, |s| s.context_menu_enabled = enabled)
}

/// Asks the Task Scheduler, which can take a while: not for the window thread.
pub fn apply_autostart(app: &AppHandle, enabled: bool) -> AppResult<Settings> {
    if enabled {
        enable_startup(app);
    } else {
        crate::startup::remove_logon_task();
        app.autolaunch()
            .disable()
            .map_err(|e| AppError::Other(format!("Could not change start-up setting: {e}")))?;
    }
    update_settings(app, |s| s.autostart_enabled = enabled)
}

/// Starts the program at sign-in: through a log-on task (immediate) when Windows allows it,
/// otherwise through the Run entry (Windows starts those a few seconds late).
pub fn enable_startup(app: &AppHandle) {
    let al = app.autolaunch();
    let task = crate::package::launch_exe()
        .map(|exe| crate::startup::set_logon_task(&exe, crate::cli::ARG_AUTOSTART))
        .unwrap_or(false);
    if task {
        // One way of starting is enough.
        let _ = al.disable();
    } else {
        let _ = al.enable();
    }
}
