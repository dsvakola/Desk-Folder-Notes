//! Passing a request on to the program that is already running: the sending half.
//!
//! "New Desk & Folder Note" on the right-click menu starts the program a second time, only to
//! tell the running one what to do. Loading everything for that takes a while, above all when
//! the PC is busy. So the running program keeps a hidden window open for requests (see
//! `requests.rs`), and a second start leaves its request there before anything is loaded.
//!
//! The menu component of the Store package (shellext) is built with this file as well, so both
//! always speak the same language.

/// Marks a message as one of ours.
pub const MARK: usize = 0x4446_4E31;
/// The answer that tells the sender its request was taken.
pub const TAKEN: isize = 0x4446;
/// How long a request waits for the running program to take it.
const WAIT_MS: u32 = 3000;

/// Window class of the requests window.
pub fn window_class(identifier: &str) -> String {
    format!("{identifier}-requests")
}

/// The arguments as one text, separated by NUL (which no argument can contain).
pub fn pack(args: &[String]) -> Vec<u16> {
    args.join("\0").encode_utf16().collect()
}

/// Gives the arguments to the running program. False when there is none, or it does not
/// answer: then the program has to be started as usual.
#[cfg(windows)]
pub fn send(identifier: &str, args: &[String]) -> bool {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, FindWindowExW, GetWindowThreadProcessId, HWND_MESSAGE,
        SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA,
    };
    use windows::core::{HSTRING, PCWSTR};

    let class = HSTRING::from(window_class(identifier));
    let text = pack(args);
    // SAFETY: plain Win32 calls; every buffer outlives them.
    unsafe {
        let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, &class, PCWSTR::null()) else {
            return false;
        };
        // The user has just chosen this command, so its sender may come to the front. Hand that
        // right on: the note is shown by the running program.
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let data = COPYDATASTRUCT {
            dwData: MARK,
            cbData: std::mem::size_of_val(text.as_slice()) as u32,
            lpData: text.as_ptr() as *mut core::ffi::c_void,
        };
        let mut answer = 0usize;
        let sent = SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            WAIT_MS,
            Some(&mut answer),
        );
        sent.0 != 0 && answer == TAKEN as usize
    }
}
