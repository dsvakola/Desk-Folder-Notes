//! What Windows does with menus, the front and the keyboard while a check runs, written down with
//! the time. When a click or a letter goes astray, this shows where it went.

use crate::win;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GUITHREADINFO, GetGUIThreadInfo, GetWindowThreadProcessId, MSG, PM_REMOVE,
    PeekMessageW,
};

static LINES: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());
static PROGRAM: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);

const NAMES: [(u32, &str); 10] = [
    (0x0003, "to the front"),
    (0x0004, "menu starts"),
    (0x0005, "menu ends"),
    (0x0006, "menu window opens"),
    (0x0007, "menu window closes"),
    (0x0008, "mouse captured"),
    (0x0009, "mouse released"),
    (0x8000, "made"),
    (0x8002, "shown"),
    (0x8003, "hidden"),
];

/// Writes a line down with the present time.
pub fn note(line: String) {
    if let Ok(mut l) = LINES.lock() {
        l.push((Instant::now(), line));
    }
}

fn named(h: isize) -> String {
    if h == 0 {
        return "nothing".into();
    }
    let whose = if win::pid_of(h) == PROGRAM.load(Ordering::Relaxed) {
        "note program"
    } else {
        "other"
    };
    format!(
        "{} {:?} {h:#x} ({whose})",
        win::class_of(h),
        win::title_of(h)
    )
}

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    let whole_window = object == 0 && child == 0;
    let h = h.0 as isize;
    let Some((_, name)) = NAMES.iter().find(|(e, _)| *e == event) else {
        return;
    };
    // Of making and showing, only windows of the note program matter.
    let ours = || win::pid_of(h) == PROGRAM.load(Ordering::Relaxed);
    if event < 0x8000 || (whole_window && ours()) {
        note(format!("{name}: {}", named(h)));
    }
}

/// Who has the keyboard and the mouse, as the thread of the front window sees it.
fn hands() -> String {
    let front = win::front();
    let mut gi = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: only reads; the structure has its size set.
    unsafe {
        let thread = GetWindowThreadProcessId(win::hwnd(front), None);
        let _ = GetGUIThreadInfo(thread, &mut gi);
    }
    let at = |h: HWND| {
        if h.is_invalid() {
            "-".into()
        } else {
            win::class_of(h.0 as isize)
        }
    };
    format!(
        "front {} | keyboard {} | mouse held by {} | state {:#x}",
        win::class_of(front),
        at(gi.hwndFocus),
        at(gi.hwndCapture),
        gi.flags.0
    )
}

pub struct Recorder(Option<JoinHandle<()>>);

impl Recorder {
    /// Starts writing down; `pid` is the note program.
    pub fn start(pid: u32) -> Self {
        PROGRAM.store(pid, Ordering::Relaxed);
        STOP.store(false, Ordering::Relaxed);
        Self(Some(std::thread::spawn(|| {
            // SAFETY: hooks that are called on this thread only, and removed below.
            let hooks: Vec<HWINEVENTHOOK> = unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                [(0x0003, 0x0009), (0x8000, 0x8003)]
                    .iter()
                    .map(|(a, b)| SetWinEventHook(*a, *b, None, Some(on_event), 0, 0, 0))
                    .collect()
            };
            let mut last = String::new();
            while !STOP.load(Ordering::Relaxed) {
                let mut m = MSG::default();
                // SAFETY: the message loop of this thread.
                unsafe {
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                }
                let now = hands();
                if now != last {
                    note(now.clone());
                    last = now;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            for h in hooks {
                // SAFETY: made above on this thread.
                unsafe {
                    let _ = UnhookWinEvent(h);
                }
            }
        })))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        STOP.store(true, Ordering::Relaxed);
        if let Some(t) = self.0.take() {
            let _ = t.join();
        }
    }
}

/// What was written down from `before` ahead of `at` until now, with the ms before or after `at`.
pub fn around(at: Instant, before: Duration) -> Vec<String> {
    let Ok(l) = LINES.lock() else {
        return Vec::new();
    };
    let from = at.checked_sub(before).unwrap_or(at);
    l.iter()
        .filter(|(t, _)| *t >= from)
        .map(|(t, s)| {
            let ms = if *t >= at {
                (*t - at).as_secs_f64() * 1000.0
            } else {
                (at - *t).as_secs_f64() * -1000.0
            };
            format!("      {ms:8.1} ms  {s}")
        })
        .collect()
}

pub fn forget() {
    if let Ok(mut l) = LINES.lock() {
        l.clear();
    }
}
