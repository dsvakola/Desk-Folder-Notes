//! Which window is in front, and which one has the keyboard.
#![cfg(windows)]

use windows::Win32::Foundation::HWND;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, INPUT, INPUT_0, INPUT_MOUSE, LASTINPUTINFO, MOUSEINPUT, SendInput, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GA_ROOT, GW_HWNDPREV, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetShellWindow, GetWindow, GetWindowThreadProcessId, IsWindowVisible, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
};
use windows::core::{PCWSTR, w};

/// Window class of an Explorer folder window.
pub const CABINET: &str = "CabinetWClass";

/// The class name of a window (empty when there is no such window).
pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer is valid for the length given; a stale handle only gives 0.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn process_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: only reads window information.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// Lets the calling thread go before the ordinary work of other programs. For the threads that
/// serve the notes: they have little to do, and a note must stay quick while a build or a video
/// conversion keeps every processor busy.
pub fn stay_quick() {
    // SAFETY: changes the priority of the calling thread only.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
}

/// True while the user is writing or clicking in a window of this program.
pub fn in_use() -> bool {
    const PAUSE: u32 = 1000;
    let mut last = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` has its size set; the calls only read information.
    unsafe {
        process_of(GetForegroundWindow()) == GetCurrentProcessId()
            && GetLastInputInfo(&mut last).as_bool()
            && GetTickCount().wrapping_sub(last.dwTime) < PAUSE
    }
}

/// Brings a window of this program to the front with the keyboard.
/// Must run on the thread that owns the window.
///
/// The input of this program and of the program in front are never tied together for this
/// (`AttachThreadInput`): if the other one is busy, both would stop responding.
pub fn bring_forward(target: HWND) {
    // SAFETY: plain Win32 calls on window handles; every failure is harmless.
    unsafe {
        if !IsWindowVisible(target).as_bool() {
            let _ = SetWindowPos(
                target,
                None,
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if GetForegroundWindow() != target {
            let _ = SetForegroundWindow(target);
        }
        if GetForegroundWindow() != target {
            // Windows lets the program that had the last input come to the front. An empty
            // mouse event (no movement, no button) makes this program that one.
            let nothing = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT::default(),
                },
            };
            SendInput(&[nothing], std::mem::size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(target);
        }
        let _ = SetFocus(Some(target));
    }
}

/// True when Explorer (its desktop, menus and folder windows) or this program is in front:
/// then a new note may take the keyboard without disturbing work in another program.
pub fn may_take_keyboard() -> bool {
    // SAFETY: the calls only read window information.
    unsafe {
        let front = GetForegroundWindow();
        if front.0.is_null() {
            return true;
        }
        let pid = process_of(front);
        if pid == GetCurrentProcessId() || pid == process_of(GetShellWindow()) {
            return true;
        }
        // Folder windows can run in a process of their own.
        class_name(GetAncestor(front, GA_ROOT)) == CABINET
    }
}

/// Puts `target` directly above the desktop (Progman and its WorkerW layers), below every
/// other window, without giving it the keyboard. `HWND_BOTTOM` would hide it behind the
/// desktop itself. With `show` a hidden window appears there.
pub fn place_above_desktop(target: HWND, show: bool) {
    let is_desktop = |h: HWND| matches!(class_name(h).as_str(), "Progman" | "WorkerW");
    // SAFETY: plain Win32 calls on window handles; every failure is harmless.
    unsafe {
        let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if show {
            flags |= SWP_SHOWWINDOW;
        }
        let above = FindWindowW(w!("Progman"), PCWSTR::null())
            .ok()
            .and_then(|mut floor| {
                while let Ok(prev) = GetWindow(floor, GW_HWNDPREV) {
                    if prev.0.is_null() || !is_desktop(prev) {
                        break;
                    }
                    floor = prev;
                }
                GetWindow(floor, GW_HWNDPREV).ok()
            })
            .filter(|a| !a.0.is_null() && *a != target);
        if above.is_none() {
            flags |= SWP_NOZORDER;
        }
        if show || above.is_some() {
            let _ = SetWindowPos(target, above, 0, 0, 0, 0, flags);
        }
    }
}
