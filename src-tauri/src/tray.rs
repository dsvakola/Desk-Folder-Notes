//! System tray icon and menu. The app has no taskbar button; the tray is its home.

use crate::cli::NoteTarget;
use crate::commands;
use crate::error::{AppError, AppResult};
use crate::state::{AppState, TrayChecks};
use crate::ui;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub fn create(app: &AppHandle) -> AppResult<()> {
    let s = app.state::<AppState>().settings();

    let new_note = MenuItem::with_id(app, "new", "New Note", true, None::<&str>)?;
    let list = MenuItem::with_id(app, "list", "Notes list", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "Start with Windows",
        true,
        s.autostart_enabled,
        None::<&str>,
    )?;
    let ctx = CheckMenuItem::with_id(
        app,
        "ctxmenu",
        "Show in right-click menu",
        true,
        s.context_menu_enabled,
        None::<&str>,
    )?;
    let help = MenuItem::with_id(app, "help", "Help", true, None::<&str>)?;
    let about = MenuItem::with_id(app, "about", "About", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Exit", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &new_note, &list, &sep1, &autostart, &ctx, &sep2, &help, &about, &quit,
        ],
    )?;

    if let Ok(mut g) = app.state::<AppState>().tray_checks.lock() {
        *g = Some(TrayChecks {
            autostart: autostart.clone(),
            context_menu: ctx.clone(),
        });
    }

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| AppError::Other("The app icon is missing.".into()))?;

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .tooltip("Desk & Folder Notes")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            // The menu calls this on the window thread. Everything that builds a window,
            // writes to disk or asks Windows for something goes to a worker.
            match event.id.as_ref() {
                "new" => beside(app, |a| ui::new_note(a, NoteTarget::Desktop, None)),
                "list" => beside(app, ui::show_main),
                "help" => beside(app, ui::show_help),
                "about" => beside(app, ui::show_about),
                "autostart" => beside(app, |a| {
                    let on = !a.state::<AppState>().settings().autostart_enabled;
                    commands::apply_autostart(a, on).map(|_| ())
                }),
                "ctxmenu" => beside(app, |a| {
                    let on = !a.state::<AppState>().settings().context_menu_enabled;
                    commands::apply_context_menu(a, on).map(|_| ())
                }),
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                beside(tray.app_handle(), ui::show_main);
            }
        })
        .build(app)?;
    Ok(())
}

/// Runs a menu action on a worker thread.
fn beside(app: &AppHandle, action: impl FnOnce(&AppHandle) -> AppResult<()> + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = action(&app) {
            eprintln!("Tray action failed: {e}");
            // A tick mark that was clicked goes back to what is true.
            sync_checks(&app);
        }
    });
}

/// Keeps the tray tick marks in step with the saved settings.
pub fn sync_checks(app: &AppHandle) {
    let state = app.state::<AppState>();
    let s = state.settings();
    // Changing a tick mark waits for the window thread, so nothing may be locked meanwhile.
    let checks = state.tray_checks.lock().ok().and_then(|g| g.clone());
    if let Some(c) = checks {
        let _ = c.autostart.set_checked(s.autostart_enabled);
        let _ = c.context_menu.set_checked(s.context_menu_enabled);
    }
}
