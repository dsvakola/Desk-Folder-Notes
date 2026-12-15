//! Desk & Folder Notes: offline sticky notes for the Windows desktop and Explorer folders.

mod autosave;
mod backup;
mod cli;
mod commands;
mod context_menu;
mod error;
mod explorer;
mod geometry;
mod migrate;
mod notes;
mod package;
mod paths;
mod settings;
mod startup;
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
        Action::NewNote(target) => ui::new_note(app, target, None),
        // Started by Windows at sign-in: stay quietly in the tray.
        Action::Autostart => Ok(()),
        // Asked by the uninstaller to close: leave, so the tray icon goes away with the program.
        Action::Quit => {
            app.exit(0);
            Ok(())
        }
        // Started again by the user: bring up the notes list.
        Action::None => ui::show_main(app),
    };
    if let Err(e) = r {
        eprintln!("Action failed: {e}");
    }
}

/// First run turns on the defaults; every run refreshes the right-click and start-up entries
/// so they always point at the current program location.
fn apply_startup_settings(app: &AppHandle) {
    // A development run must not point the right-click and start-up entries at the dev build.
    if cfg!(debug_assertions) {
        return;
    }
    // Entries and start-up tasks made under the program's earlier name.
    context_menu::remove_legacy();
    startup::remove_legacy();
    let s = app.state::<AppState>().settings();
    if !s.first_run_done {
        let _ = commands::apply_autostart(app, s.autostart_enabled);
        let _ = commands::apply_context_menu(app, s.context_menu_enabled);
        let state = app.state::<AppState>();
        if let Ok(mut g) = state.settings.lock() {
            g.first_run_done = true;
        }
        let _ = settings::save(&state.data_dir, &state.settings());
    } else {
        if s.context_menu_enabled
            && let Ok(exe) = package::launch_exe()
        {
            let _ = context_menu::register(&exe);
        }
        // Rewrites the start-up entry too, so it follows the program if it was moved or rebuilt.
        if s.autostart_enabled {
            commands::enable_startup(app);
        }
    }
}

/// Saves changed notes in the background, so typing and dragging never wait for the disk.
/// Also makes the start-up backup, and a backup every few minutes while notes change.
fn start_note_saver(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        const TICK_MS: u64 = 700;
        const STARTUP_BACKUP: u64 = 30_000 / TICK_MS;
        const EVERY: u64 = 2 * 60_000 / TICK_MS;
        let mut ticks: u64 = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(TICK_MS));
            app.state::<AppState>().flush_notes();
            ticks += 1;
            if ticks == STARTUP_BACKUP {
                autosave::auto(&app);
            } else if ticks.is_multiple_of(EVERY) {
                autosave::periodic(&app);
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // A second start with --new-note hands over to the running instance, which must then be
    // allowed to bring its pane to the front.
    if std::env::args().any(|a| a == "--new-note") {
        // SAFETY: plain Win32 call; failure only means the pane may not take the focus.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
            );
        }
    }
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
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            // Notes made under the earlier name ("Memory Notes") come along on the first start.
            migrate::from_earlier_name(&data_dir);
            app.manage(AppState::new(data_dir));
            let handle = app.handle().clone();
            // The tray icon comes first; everything else follows in the background.
            tray::create(&handle)?;
            let later = handle.clone();
            std::thread::spawn(move || {
                apply_startup_settings(&later);
                start_note_saver(&later);
                autosave::watch_session_end(later.clone());
                explorer::start(later.clone());
                // Bring back the desktop notes that were on screen last time.
                ui::restore_notes(&later);
            });
            let args: Vec<String> = std::env::args().collect();
            // Autostart stays quietly in the tray; a start by the user opens the list.
            handle_action(&handle, cli::parse(&args));
            Ok(())
        })
        .on_window_event(|window, event| {
            // Moving or resizing a note remembers its place.
            if matches!(event, WindowEvent::Moved(_) | WindowEvent::Resized(_))
                && ui::note_id(window.label()).is_some()
            {
                ui::record_geometry(window.app_handle(), window.label());
            }
            // Closing the notes list, About or Help only hides it; the app lives in the tray.
            if let WindowEvent::CloseRequested { api, .. } = event
                && matches!(window.label(), ui::MAIN | ui::ABOUT | ui::HELP)
            {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::pane_content_height,
            commands::get_app_info,
            commands::get_settings,
            commands::set_context_menu,
            commands::set_autostart,
            commands::new_note,
            commands::open_note,
            commands::folder_strips,
            commands::add_strip,
            commands::pane_ready,
            commands::take_focus,
            commands::note_to_back,
            commands::close_note,
            commands::delete_note,
            commands::get_note,
            commands::save_note_content,
            commands::set_note_colour,
            commands::list_notes,
            commands::restore_note,
            commands::purge_note,
            commands::empty_trash,
            commands::open_about,
            commands::open_help,
            commands::get_backup_info,
            commands::set_backup_enabled,
            commands::choose_backup_folder,
            commands::reset_backup_folder,
            commands::backup_now,
            commands::restore_backup,
            commands::show_notes_list,
            commands::open_link,
            commands::quit_app,
        ])
        .build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|app, event| {
            // Whatever the way out, the notes are written before the program ends.
            match event {
                // Without a notes list window open, the last note closing must not end the
                // program: it lives in the tray until Exit is chosen.
                tauri::RunEvent::ExitRequested { code, api, .. } if code.is_none() => {
                    api.prevent_exit();
                }
                tauri::RunEvent::Exit => {
                    app.state::<AppState>().flush_notes();
                    autosave::auto_blocking(app);
                    explorer::give_back_all();
                }
                _ => {}
            }
        }),
        Err(e) => eprintln!("Desk & Folder Notes could not start: {e}"),
    }
}
