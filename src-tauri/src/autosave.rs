//! Automatic backup: when a note is added, now and then while notes change, when the program
//! ends, and when Windows signs out, restarts or shuts down.

use crate::backup;
use crate::error::{AppError, AppResult};
use crate::notes;
use crate::state::AppState;
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};

/// Event sent to every window after a backup ran or its settings changed.
pub const BACKUP_CHANGED: &str = "backup-changed";

#[derive(Debug, Default, Clone)]
pub struct BackupStatus {
    /// Unix ms of the last successful backup check (0 = none yet in this run).
    pub last: u64,
    /// Message of the last failure; empty when the last attempt worked.
    pub error: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub enabled: bool,
    /// The folder in use.
    pub path: String,
    /// False while the default folder is in use.
    pub custom: bool,
    pub last_backup: u64,
    pub error: String,
}

pub fn info(app: &AppHandle) -> BackupInfo {
    let state = app.state::<AppState>();
    let s = state.settings();
    let st = state.backup.lock().map(|g| g.clone()).unwrap_or_default();
    BackupInfo {
        enabled: s.backup_enabled,
        path: backup::effective_dir(&s.backup_path).display().to_string(),
        custom: !s.backup_path.trim().is_empty(),
        last_backup: st.last,
        error: st.error,
    }
}

/// Local time stamp for backup file names.
fn stamp() -> String {
    #[cfg(windows)]
    {
        // SAFETY: plain Win32 call that only reads the clock.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        )
    }
    #[cfg(not(windows))]
    {
        backup::stamp_utc(notes::now_ms())
    }
}

/// Makes one backup now (skipped quietly when nothing changed since the last one).
pub fn run_now(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    // One backup at a time. The status is locked only to change it, so a window that asks for
    // it never waits for the disk.
    let _one = state
        .backup_running
        .lock()
        .map_err(|_| AppError::Other("A backup is already running.".into()))?;
    state.flush_notes();
    // Changes made from here on belong to the next backup.
    state.backup_pending.store(false, Ordering::Release);
    let dir = backup::effective_dir(&state.settings().backup_path);
    let result = state
        .book
        .copy()
        .and_then(|n| notes::to_bytes(&n))
        .and_then(|bytes| backup::write(&dir, &bytes, &stamp()));
    if result.is_err() {
        state.backup_pending.store(true, Ordering::Release);
    }
    if let Ok(mut status) = state.backup.lock() {
        match &result {
            Ok(_) => {
                status.last = notes::now_ms();
                status.error.clear();
            }
            Err(e) => status.error = e.to_string(),
        }
    }
    let _ = app.emit(BACKUP_CHANGED, ());
    result.map(|_| ())
}

/// Backs up in the background when automatic backup is on.
pub fn auto(app: &AppHandle) {
    if !app.state::<AppState>().settings().backup_enabled {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let _ = run_now(&app);
    });
}

/// Backs up before the program ends (waits until done).
pub fn auto_blocking(app: &AppHandle) {
    if app.state::<AppState>().settings().backup_enabled {
        let _ = run_now(app);
    }
}

/// Called every few minutes: backs up when notes changed since the last backup.
pub fn periodic(app: &AppHandle) {
    if app
        .state::<AppState>()
        .backup_pending
        .load(Ordering::Acquire)
    {
        auto(app);
    }
}

/// Watches for Windows signing out, restarting or shutting down, and backs up first.
#[cfg(windows)]
pub fn watch_session_end(app: AppHandle) {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
        TranslateMessage, WINDOW_EX_STYLE, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW, WS_POPUP,
    };
    use windows::core::w;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_QUERYENDSESSION => LRESULT(1),
            WM_ENDSESSION => {
                if wp.0 != 0
                    && let Some(app) = APP.get()
                {
                    auto_blocking(app);
                }
                LRESULT(0)
            }
            // SAFETY: forwards the unhandled message unchanged.
            _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
        }
    }

    if APP.set(app).is_err() {
        return;
    }
    std::thread::spawn(|| {
        // SAFETY: plain Win32 calls on this thread, which owns the hidden window and its loop.
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            let class = w!("DeskFolderNotesSessionWatcher");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module.into(),
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return;
            }
            // A top-level window that is never shown: only those get the end-of-session messages.
            let Ok(_win) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("Desk & Folder Notes"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module.into()),
                None,
            ) else {
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

#[cfg(not(windows))]
pub fn watch_session_end(_app: AppHandle) {}
