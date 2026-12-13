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

    let new_note = MenuItem::with_id(app, "new", "New Memory Note", true, None::<&str>)?;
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
    let about = MenuItem::with_id(app, "about", "About Memory Notes", true, None::<&str>)?;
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
        .tooltip("Memory Notes")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let r = match event.id.as_ref() {
                "new" => {
                    let a = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = ui::new_note(&a, NoteTarget::Desktop, None) {
                            eprintln!("Tray action failed: {e}");
                        }
                    });
                    Ok(())
                }
                "list" => ui::show_main(app),
                "help" => ui::show_help(app),
                "about" => {
                    let a = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = ui::show_about(&a) {
                            eprintln!("Tray action failed: {e}");
                        }
                    });
                    Ok(())
                }
                "autostart" => {
                    let on = !app.state::<AppState>().settings().autostart_enabled;
                    commands::apply_autostart(app, on).map(|_| ())
                }
                "ctxmenu" => {
                    let on = !app.state::<AppState>().settings().context_menu_enabled;
                    commands::apply_context_menu(app, on).map(|_| ())
                }
                "quit" => {
                    app.exit(0);
                    Ok(())
                }
                _ => Ok(()),
            };
            if let Err(e) = r {
                eprintln!("Tray action failed: {e}");
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = ui::show_main(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Keeps the tray tick marks in step with the saved settings.
pub fn sync_checks(app: &AppHandle) {
    let s = app.state::<AppState>().settings();
    if let Ok(g) = app.state::<AppState>().tray_checks.lock()
        && let Some(c) = g.as_ref()
    {
        let _ = c.autostart.set_checked(s.autostart_enabled);
        let _ = c.context_menu.set_checked(s.context_menu_enabled);
    }
}
