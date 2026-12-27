//! Requests from a second start of the program, or from the right-click menu: the receiving
//! half of `handover.rs`. A hidden window takes them, on a thread that does nothing else, so
//! whoever sends one gets the answer at once, however busy the program is.

use crate::cli::{self, Action};
use crate::handover::{MARK, TAKEN, window_class};
use std::sync::OnceLock;
use tauri::AppHandle;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
    HWND_MESSAGE, MSG, MSGFLT_ALLOW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_COPYDATA, WNDCLASSW,
};
use windows::core::{HSTRING, PCWSTR};

type Handler = fn(&AppHandle, Action);
static RECEIVER: OnceLock<(AppHandle, Handler)> = OnceLock::new();

/// What a received text asks for.
fn unpack(text: &[u16]) -> Action {
    let text = String::from_utf16_lossy(text);
    // The first argument is always the program's own name.
    let args: Vec<&str> = std::iter::once("").chain(text.split('\0')).collect();
    cli::parse(&args)
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != WM_COPYDATA {
        // SAFETY: forwards the unhandled message unchanged.
        return unsafe { DefWindowProcW(h, msg, wp, lp) };
    }
    // SAFETY: Windows passes a valid structure, whose data lives as long as this call.
    let text: Vec<u16> = unsafe {
        let data = &*(lp.0 as *const COPYDATASTRUCT);
        if data.dwData != MARK {
            return LRESULT(0);
        }
        if data.lpData.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_ne_bytes(*b))
                .collect()
        }
    };
    let Some((app, handle)) = RECEIVER.get() else {
        return LRESULT(0);
    };
    // Only passes the request on, so the sender (Explorer, sometimes) never waits.
    handle(app, unpack(&text));
    LRESULT(TAKEN)
}

/// Opens the requests window. `handle` must return at once.
pub fn listen(app: &AppHandle, handle: Handler) {
    let class = HSTRING::from(window_class(&app.config().identifier));
    if RECEIVER.set((app.clone(), handle)).is_err() {
        return;
    }
    std::thread::spawn(move || {
        // SAFETY: plain Win32 calls on this thread, which owns the window and its loop.
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else {
                return;
            };
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module.into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return;
            }
            let Ok(window) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                &class,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(module.into()),
                None,
            ) else {
                return;
            };
            // Explorer's requests also arrive when this program runs as administrator.
            let _ = ChangeWindowMessageFilterEx(window, WM_COPYDATA, MSGFLT_ALLOW, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::NoteTarget;
    use crate::handover::pack;

    fn sent(args: &[&str]) -> Action {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        unpack(&pack(&args))
    }

    #[test]
    fn requests_arrive_as_they_were_sent() {
        assert_eq!(
            sent(&["--new-note", "E:\\My Files\\\u{928}\u{94b}\u{91f} & more"]),
            Action::NewNote(NoteTarget::Folder(
                "E:\\My Files\\\u{928}\u{94b}\u{91f} & more".into()
            ))
        );
        assert_eq!(
            sent(&["--new-note", "--desktop"]),
            Action::NewNote(NoteTarget::Desktop)
        );
        assert_eq!(sent(&["--quit"]), Action::Quit);
        assert_eq!(sent(&["--autostart"]), Action::Autostart);
        // A plain second start: bring up the notes list.
        assert_eq!(sent(&[]), Action::None);
    }

    #[test]
    fn each_program_has_its_own_window() {
        assert_eq!(
            window_class("com.vidyasagaracademy.desk-folder-notes"),
            "com.vidyasagaracademy.desk-folder-notes-requests"
        );
    }
}
