//! Memory Notes: offline sticky notes for the Windows desktop and Explorer folders.

mod cli;
mod commands;
mod context_menu;
mod error;
mod settings;
mod state;
mod tray;
mod ui;

use cli::Action;
use state::AppState;
use tauri::{AppHandle, Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

/// Runs on a worker thread: building a window on the main thread can deadlock on Windows.
fn handle_action(app: &AppHandle, action: Action) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { run_action(&app, action) });
}

fn run_action(app: &AppHandle, action: Action) {
    let r = match action {
        Action::NewNote(target) => ui::new_note(app, target),
        // Started by Windows at sign-in: stay quietly in the tray.
        Action::Autostart => Ok(()),
        // Started again by the user: bring up the notes list.
        Action::None => ui::show_main(app),
    };
    if let Err(e) = r {
        eprintln!("Action failed: {e}");
    }
}

/// First run turns on the defaults; every run refreshes the right-click entries
/// so they always point at the current program location.
fn apply_startup_settings(app: &AppHandle) {
    let s = app.state::<AppState>().settings();
    if !s.first_run_done {
        let _ = commands::apply_autostart(app, s.autostart_enabled);
        let _ = commands::apply_context_menu(app, s.context_menu_enabled);
        let state = app.state::<AppState>();
        if let Ok(mut g) = state.settings.lock() {
            g.first_run_done = true;
        }
        let _ = settings::save(&state.data_dir, &state.settings());
    } else if s.context_menu_enabled
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = context_menu::register(&exe);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        // Must be registered first: a second start hands its arguments to this one.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            handle_action(app, cli::parse(&argv));
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![cli::ARG_AUTOSTART]),
        ))
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            app.manage(AppState::new(data_dir));
            let handle = app.handle().clone();
            tray::create(&handle)?;
            apply_startup_settings(&handle);
            let args: Vec<String> = std::env::args().collect();
            // Autostart stays quietly in the tray; a start by the user opens the list.
            handle_action(&handle, cli::parse(&args));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the notes list or About only hides it; the app lives in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event
                && (window.label() == ui::MAIN || window.label() == ui::ABOUT)
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::get_settings,
            commands::set_context_menu,
            commands::set_autostart,
            commands::new_note,
            commands::open_about,
            commands::show_notes_list,
            commands::open_link,
            commands::quit_app,
        ])
        .build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => eprintln!("Memory Notes could not start: {e}"),
    }
}
