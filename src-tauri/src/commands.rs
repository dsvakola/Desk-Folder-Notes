//! Commands called from the UI through `api.ts`.

use crate::cli::NoteTarget;
use crate::context_menu;
use crate::error::{AppError, AppResult};
use crate::settings::{self, Settings};
use crate::state::AppState;
use crate::{tray, ui};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

pub const WEBSITE: &str = "https://vsa.edu.in/software/";
pub const EMAIL: &str = "softinquiry@vsa.edu.in";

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
        name: "Memory Notes".into(),
        version: info.version.to_string(),
        publisher: "Vidyasagar Academy".into(),
        developers: "Prof. Dattaraj S. Vidyasagar & Prof. Yash D. Vidyasagar".into(),
        website: WEBSITE.into(),
        email: EMAIL.into(),
        license: "GPL-3.0-only".into(),
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings()
}

#[tauri::command]
pub fn set_context_menu(app: AppHandle, enabled: bool) -> AppResult<Settings> {
    apply_context_menu(&app, enabled)
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> AppResult<Settings> {
    apply_autostart(&app, enabled)
}

// Commands that create windows must be async: a sync command runs on the
// main thread, and building a webview there deadlocks on Windows.
#[tauri::command]
pub async fn new_note(app: AppHandle, folder: Option<String>) -> AppResult<()> {
    let target = match folder {
        Some(p) if !p.trim().is_empty() => NoteTarget::Folder(p),
        _ => NoteTarget::Desktop,
    };
    ui::new_note(&app, target)
}

#[tauri::command]
pub async fn open_about(app: AppHandle) -> AppResult<()> {
    ui::show_about(&app)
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

pub fn apply_context_menu(app: &AppHandle, enabled: bool) -> AppResult<Settings> {
    if enabled {
        context_menu::register(&std::env::current_exe()?)?;
    } else {
        context_menu::unregister()?;
    }
    update_settings(app, |s| s.context_menu_enabled = enabled)
}

pub fn apply_autostart(app: &AppHandle, enabled: bool) -> AppResult<Settings> {
    let al = app.autolaunch();
    let r = if enabled { al.enable() } else { al.disable() };
    r.map_err(|e| AppError::Other(format!("Could not change start-up setting: {e}")))?;
    update_settings(app, |s| s.autostart_enabled = enabled)
}
