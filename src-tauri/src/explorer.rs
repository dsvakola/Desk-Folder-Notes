//! The notes pane of Explorer folder windows.
//!
//! A small watcher thread listens to Windows accessibility events (no polling):
//! it learns when an Explorer window appears, closes, changes folder or tab,
//! moves, resizes or is minimised. Each Explorer window whose visible folder has
//! notes gets one transparent pane docked at its right edge, as tall as the window.
//! The pane shows that folder's notes as horizontal strips (see `pane.ts`).

use crate::geometry::Rect;
use crate::notes::NoteKind;
use crate::paths;
use crate::state::AppState;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellWindows, IWebBrowser2, ShellExecuteW, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GA_ROOT, GW_HWNDPREV, GWL_EXSTYLE, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetParent, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, HWND_TOP, IsIconic, KillTimer, MSG, SW_SHOWNORMAL,
    SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW,
    SetForegroundWindow, SetTimer, SetWindowPos, TranslateMessage, WS_EX_TOPMOST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUI_INMOVESIZE, GUITHREADINFO, GetGUIThreadInfo, GetWindowPlacement, IsZoomed,
    SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SetWindowPlacement, WINDOWPLACEMENT,
    WPF_ASYNCWINDOWPLACEMENT,
};
use windows::core::{Interface, PCWSTR, w};

const CABINET: &str = "CabinetWClass";
const PANE_PREFIX: &str = "pane-";
/// Pane width as a share of the Explorer window, and its least width in logical pixels.
const PANE_SHARE: f64 = 0.15;
const PANE_MIN: f64 = 220.0;
/// In overlay mode (no room beside the window) the pane starts this far (logical px) below the
/// window top, so Explorer's title bar, tabs, caption buttons and search box stay uncovered.
const OVERLAY_TOP: f64 = 128.0;
/// Explorer is never narrowed below this width (logical px) to make room for the pane.
const EXPLORER_MIN: f64 = 640.0;
/// How long a request to focus a new strip stays valid.
const FOCUS_MS: u128 = 5000;
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const WINEVENT_OUTOFCONTEXT: u32 = 0;
/// Waits this long after the last event before asking Explorer where it is.
const SETTLE_MS: u32 = 40;
/// Pause between looks while the Explorer window in front is not listed yet, and how many.
const RETRY_MS: u32 = 700;
const RETRIES: u8 = 12;
/// Looks after start-up, every few seconds, until Explorer has surely started.
const STARTUP_MS: u32 = 4000;
const STARTUP_LOOKS: u8 = 15;
/// SID_STopLevelBrowser: asks a shell window for the browser of its active tab.
const SID_TOP_LEVEL_BROWSER: windows::core::GUID =
    windows::core::GUID::from_u128(0x4c96be40_915c_11cf_99d3_00aa004ae837);

/// One Explorer window as last seen.
#[derive(Debug, Clone)]
struct ExWin {
    hwnd: isize,
    pid: u32,
    /// Key of the folder in the visible tab (None for This PC and other virtual folders).
    active: Option<String>,
    /// Keys of the folders of every tab.
    tabs: Vec<String>,
    rect: Rect,
    iconic: bool,
}

/// The pane of one Explorer window.
#[derive(Debug, Clone)]
struct Pane {
    label: String,
    /// Folder key whose notes the pane shows.
    key: String,
    /// The pane's page is loaded and may be shown.
    ready: bool,
    /// The window's visible tab has notes.
    visible: bool,
    /// Height of the strips in physical px (0 until the page reports it). The pane is only this
    /// tall, so the desktop below it stays clickable.
    content_h: f64,
}

/// The ready-made pane.
#[derive(Default)]
struct Spare {
    label: Option<String>,
    ready: bool,
    counter: u32,
}

struct Hub {
    app: AppHandle,
    windows: Mutex<Vec<ExWin>>,
    /// Panes by Explorer window.
    panes: Mutex<HashMap<isize, Pane>>,
    /// A note that should take the keyboard focus once its pane shows (id, when asked).
    focus: Mutex<Option<(String, std::time::Instant)>>,
    sync_lock: Mutex<()>,
    /// A pane built in advance (hidden, page loaded), so a new Explorer window gets its
    /// notes at once instead of after a web view has been created.
    spare: Mutex<Spare>,
    /// Explorer windows narrowed to make room for their pane.
    shrunk: Mutex<HashMap<isize, Shrunk>>,
}

/// An Explorer window that was narrowed for its pane.
#[derive(Clone, Copy)]
struct Shrunk {
    /// Its placement before (size, and whether it was maximised), to give back later.
    original: WINDOWPLACEMENT,
    /// The outline it was given.
    target: Rect,
    /// The first move only estimated the invisible borders; check it once more.
    verify: bool,
}

static HUB: OnceLock<Hub> = OnceLock::new();

fn hub() -> Option<&'static Hub> {
    HUB.get()
}

// ---- starting the watcher ---------------------------------------------------

/// Starts the watcher thread. Safe to call once.
pub fn start(app: AppHandle) {
    let hub = Hub {
        app,
        windows: Mutex::new(Vec::new()),
        panes: Mutex::new(HashMap::new()),
        focus: Mutex::new(None),
        sync_lock: Mutex::new(()),
        spare: Mutex::new(Spare::default()),
        shrunk: Mutex::new(HashMap::new()),
    };
    if HUB.set(hub).is_err() {
        return;
    }
    std::thread::spawn(|| {
        // SAFETY: plain Win32 calls on this thread; the callbacks only run on it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let h = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            WATCH.with(|w| {
                let mut w = w.borrow_mut();
                w.global.push(h);
                w.startup = STARTUP_LOOKS;
            });
            refresh();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}

#[derive(Default)]
struct Watch {
    global: Vec<HWINEVENTHOOK>,
    /// Hooks per Explorer process.
    per_pid: HashMap<u32, Vec<HWINEVENTHOOK>>,
    timer: usize,
    /// Looks still to make because the Explorer window in front is not listed yet.
    retries: u8,
    /// Looks still to make after start-up, while Windows finishes starting Explorer.
    startup: u8,
}

thread_local! {
    static WATCH: RefCell<Watch> = RefCell::new(Watch::default());
}

// ---- events -----------------------------------------------------------------

unsafe extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // Only events about a window itself (not its caret, cursor, scroll bars...).
    if id_object != 0 || id_child != 0 || hwnd.0.is_null() {
        return;
    }
    let h = hwnd.0 as isize;
    match event {
        // The pane goes the moment its window starts to minimise, hides or closes; waiting
        // for the list of Explorer windows would leave it on screen for a while.
        EVENT_SYSTEM_MINIMIZESTART if tracked(h) => hide_pane(h),
        EVENT_OBJECT_LOCATIONCHANGE | EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => {
            on_moved(h);
        }
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE if tracked(h) => {
            hide_pane(h);
            schedule_refresh();
        }
        EVENT_SYSTEM_FOREGROUND => {
            if is_pane_window(h) {
                return;
            }
            if tracked(h) {
                restack(h);
            }
            // SAFETY: valid window handle from the event.
            if unsafe { is_explorer_window(hwnd) } {
                // A window opened soon after Windows started can take a few seconds to
                // register with Explorer: keep looking until it is listed.
                WATCH.with(|w| w.borrow_mut().retries = RETRIES);
                schedule_refresh();
            }
        }
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_NAMECHANGE
            // SAFETY: valid (or just destroyed) window handle from the event.
            if tracked(h) || unsafe { is_explorer_window(hwnd) } =>
        {
            schedule_refresh();
        }
        _ => {}
    }
}

/// Hides the pane of an Explorer window at once (it is shown again by the next placement).
fn hide_pane(explorer: isize) {
    let Some(hub) = hub() else { return };
    let label = hub
        .panes
        .lock()
        .ok()
        .and_then(|p| p.get(&explorer).map(|e| e.label.clone()));
    let Some(ph) = label.and_then(|l| pane_hwnd(&hub.app, &l)) else {
        return;
    };
    // SAFETY: asynchronous hide of a live window of this app; it never waits for the pane's thread.
    unsafe {
        let _ = SetWindowPos(
            HWND(ph as *mut core::ffi::c_void),
            None,
            0,
            0,
            0,
            0,
            SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

fn tracked(h: isize) -> bool {
    hub().is_some_and(|hub| {
        hub.windows
            .lock()
            .is_ok_and(|w| w.iter().any(|x| x.hwnd == h))
    })
}

fn is_pane_window(h: isize) -> bool {
    hub().is_some_and(|hub| {
        hub.app.webview_windows().iter().any(|(label, w)| {
            label.starts_with(PANE_PREFIX) && w.hwnd().is_ok_and(|x| x.0 as isize == h)
        })
    })
}

/// True if `hwnd`, or the top-level window it belongs to, is an Explorer window.
unsafe fn is_explorer_window(hwnd: HWND) -> bool {
    // SAFETY: the calls only read window information.
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOT);
        let top = if root.0.is_null() { hwnd } else { root };
        class_name(top) == CABINET
    }
}

unsafe fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer is valid for the length given.
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Waits for the burst of events to settle, then looks at Explorer once.
fn schedule_refresh() {
    schedule_refresh_in(SETTLE_MS);
}

fn schedule_refresh_in(ms: u32) {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        if w.timer == 0 {
            // SAFETY: a thread timer without a window; `on_timer` runs on this thread.
            w.timer = unsafe { SetTimer(None, 0, ms, Some(on_timer)) };
        }
    });
}

/// True when the Explorer window in front is not in `found` yet.
unsafe fn front_window_missing(found: &[ExWin]) -> bool {
    // SAFETY: the calls only read window information.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !is_explorer_window(fg) {
            return false;
        }
        let root = GetAncestor(fg, GA_ROOT);
        let top = if root.0.is_null() { fg } else { root };
        !found.iter().any(|w| w.hwnd == top.0 as isize)
    }
}

unsafe extern "system" fn on_timer(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    // SAFETY: ends the one-shot timer that called this.
    unsafe {
        let _ = KillTimer(None, id);
    }
    WATCH.with(|w| w.borrow_mut().timer = 0);
    // SAFETY: runs on the watcher thread, which has COM started.
    unsafe { refresh() };
}

// ---- looking at Explorer ------------------------------------------------------

/// Reads every Explorer window and its tabs. COM must be started on this thread.
unsafe fn enumerate() -> Vec<ExWin> {
    let mut by_hwnd: Vec<ExWin> = Vec::new();
    // SAFETY: COM calls on interfaces owned in this scope.
    unsafe {
        let Ok(shell) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL)
        else {
            return by_hwnd;
        };
        let count = shell.Count().unwrap_or(0);
        for i in 0..count {
            let Ok(disp) = shell.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(browser) = disp.cast::<IWebBrowser2>() else {
                continue;
            };
            let Ok(raw) = browser.HWND() else { continue };
            let hwnd = HWND(raw.0 as *mut core::ffi::c_void);
            if class_name(hwnd) != CABINET {
                continue;
            }
            let key = browser
                .LocationURL()
                .ok()
                .and_then(|u| paths::url_to_path(&u.to_string()))
                .map(|p| paths::key(&p));
            // The tab on screen is the frame's first (topmost) tab window. Background
            // tabs stay "visible" to IsWindowVisible, so compare windows instead.
            let front_tab = FindWindowExW(Some(hwnd), None, w!("ShellTabWindowClass"), None)
                .ok()
                .map(|t| t.0 as isize);
            let is_active = browser
                .cast::<IServiceProvider>()
                .ok()
                .and_then(|sp| {
                    sp.QueryService::<IShellBrowser>(&SID_TOP_LEVEL_BROWSER)
                        .ok()
                })
                .and_then(|sb| sb.QueryActiveShellView().ok())
                .and_then(|view| view.GetWindow().ok())
                .and_then(|view| tab_of(view))
                .zip(front_tab)
                .map(|(tab, front)| tab == front);
            let h = hwnd.0 as isize;
            let idx = match by_hwnd.iter().position(|w| w.hwnd == h) {
                Some(i) => i,
                None => {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    by_hwnd.push(ExWin {
                        hwnd: h,
                        pid,
                        active: None,
                        tabs: Vec::new(),
                        rect: visible_bounds(hwnd).unwrap_or(Rect::new(0, 0, 0, 0)),
                        iconic: IsIconic(hwnd).as_bool(),
                    });
                    by_hwnd.len() - 1
                }
            };
            let w = &mut by_hwnd[idx];
            if let Some(k) = key {
                if !w.tabs.contains(&k) {
                    w.tabs.push(k.clone());
                }
                if is_active.unwrap_or(true) && w.active.is_none() {
                    w.active = Some(k);
                }
            }
        }
    }
    by_hwnd
}

/// The tab window (`ShellTabWindowClass`) that holds a folder view window.
unsafe fn tab_of(view: HWND) -> Option<isize> {
    let mut h = view;
    for _ in 0..8 {
        // SAFETY: the calls only read window information.
        h = unsafe { GetParent(h) }.ok()?;
        // SAFETY: as above.
        if unsafe { class_name(h) } == "ShellTabWindowClass" {
            return Some(h.0 as isize);
        }
    }
    None
}

/// The window's visible outline (without the invisible resize border).
unsafe fn visible_bounds(hwnd: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    // SAFETY: `r` is a valid RECT of the size given.
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut r as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
    };
    // SAFETY: as above.
    let ok = ok || unsafe { GetWindowRect(hwnd, &mut r).is_ok() };
    ok.then(|| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

/// Looks at Explorer, stores what it saw, and brings the notes in line.
/// Must run on the watcher thread.
unsafe fn refresh() {
    // SAFETY: COM is started on the watcher thread.
    let found = unsafe { enumerate() };
    let Some(hub) = hub() else { return };
    // SAFETY: only reads window information.
    let missing = unsafe { front_window_missing(&found) };
    let pids: HashSet<u32> = found.iter().map(|w| w.pid).collect();
    if let Ok(mut w) = hub.windows.lock() {
        *w = found;
    }
    ensure_hooks(&pids);
    sync_async();
    // Look again soon: Explorer may not list a new window at once, and right after
    // sign-in it may not be ready at all.
    let again = WATCH.with(|w| {
        let mut w = w.borrow_mut();
        let mut ms = 0;
        if missing && w.retries > 0 {
            w.retries -= 1;
            ms = RETRY_MS;
        }
        if ms == 0 && w.startup > 0 {
            w.startup -= 1;
            ms = STARTUP_MS;
        }
        ms
    });
    if again > 0 {
        schedule_refresh_in(again);
    }
}

/// Looks at Explorer from another thread (used when a note is made from the
/// right-click menu, which may arrive before the watcher has noticed the window).
pub fn refresh_now() {
    let Some(hub) = hub() else { return };
    // SAFETY: COM is started for this call; failure because it is already started is fine.
    let found = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        enumerate()
    };
    if let Ok(mut w) = hub.windows.lock() {
        *w = found;
    }
}

/// Listens to every Explorer process (location changes and window changes).
fn ensure_hooks(pids: &HashSet<u32>) {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        for &pid in pids {
            if pid == 0 || w.per_pid.contains_key(&pid) {
                continue;
            }
            let mut hooks = Vec::new();
            for (lo, hi) in [
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_NAMECHANGE),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            ] {
                // SAFETY: out-of-context hook delivered to this thread's message loop.
                let h = unsafe {
                    SetWinEventHook(lo, hi, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT)
                };
                if !h.is_invalid() {
                    hooks.push(h);
                }
            }
            w.per_pid.insert(pid, hooks);
        }
        // Forget processes that are gone.
        let gone: Vec<u32> = w
            .per_pid
            .keys()
            .copied()
            .filter(|p| !pids.contains(p))
            .collect();
        for p in gone {
            if let Some(hs) = w.per_pid.remove(&p) {
                for h in hs {
                    // SAFETY: hooks made above on this thread.
                    unsafe {
                        let _ = UnhookWinEvent(h);
                    }
                }
            }
        }
    });
}

// ---- placing the panes -------------------------------------------------------------

fn scale_of(hwnd: isize) -> f64 {
    // SAFETY: only reads the window's DPI.
    let dpi = unsafe { GetDpiForWindow(HWND(hwnd as *mut core::ffi::c_void)) };
    if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 }
}

fn pane_label(explorer: isize) -> String {
    format!("{PANE_PREFIX}{explorer:x}")
}

fn pane_hwnd(app: &AppHandle, label: &str) -> Option<isize> {
    app.get_webview_window(label)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize)
}

/// Where in the stack a pane goes: directly above its Explorer window.
unsafe fn above_explorer(explorer: HWND, own: &HashSet<isize>) -> HWND {
    // SAFETY: only reads the window order.
    unsafe {
        let mut prev = GetWindow(explorer, GW_HWNDPREV).ok();
        while let Some(p) = prev {
            if own.contains(&(p.0 as isize)) {
                prev = GetWindow(p, GW_HWNDPREV).ok();
            } else {
                break;
            }
        }
        match prev {
            Some(p) if GetWindowLongW(p, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 => p,
            // HWND_NOTOPMOST would do nothing here: the pane is already not topmost.
            _ => HWND_TOP,
        }
    }
}

/// Usable area (taskbar excluded) of the screen that holds the window.
unsafe fn work_area(hwnd: HWND) -> Option<Rect> {
    // SAFETY: as in `monitor_areas`.
    unsafe { monitor_areas(hwnd) }.map(|(_, work)| work)
}

/// The whole monitor and its work area (without the taskbar) for a window.
unsafe fn monitor_areas(hwnd: HWND) -> Option<(Rect, Rect)> {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `mi` is a valid MONITORINFO with its size set.
    unsafe {
        let m = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(m, &mut mi).as_bool().then(|| {
            let f = |r: RECT| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
            (f(mi.rcMonitor), f(mi.rcWork))
        })
    }
}

/// The pane's rectangle for an Explorer window: beside its right edge, as tall as the
/// window; if the screen has no room there, over the window's own right edge.
fn pane_rect(win: Rect, work: Option<Rect>, scale: f64) -> Rect {
    let w = ((f64::from(win.w) * PANE_SHARE).round() as i32).max((PANE_MIN * scale).round() as i32);
    let right = win.x + win.w;
    let fits = work.is_none_or(|a| right + w <= a.x + a.w);
    if fits {
        return Rect::new(right, win.y, w, win.h);
    }
    let x = (right - w).max(win.x);
    let top = ((OVERLAY_TOP * scale).round() as i32).min(win.h);
    Rect::new(x, win.y + top, w, win.h - top)
}

/// Moves (and shows or hides) the pane of one Explorer window.
/// `restack` also puts it directly above the window in the stacking order.
fn place_pane(explorer: isize, restack: bool) {
    let Some(hub) = hub() else { return };
    let ex = HWND(explorer as *mut core::ffi::c_void);
    // SAFETY: reads window information only.
    let (rect, iconic, work) =
        unsafe { (visible_bounds(ex), IsIconic(ex).as_bool(), work_area(ex)) };
    if let Ok(mut g) = hub.windows.lock()
        && let Some(w) = g.iter_mut().find(|w| w.hwnd == explorer)
    {
        if let Some(r) = rect {
            w.rect = r;
        }
        w.iconic = iconic;
    }
    let Some(rect) = rect else { return };
    let pane = hub
        .panes
        .lock()
        .ok()
        .and_then(|g| g.get(&explorer).cloned());
    let Some(pane) = pane.filter(|p| p.ready) else {
        return;
    };
    if !iconic && rect.w > 0 {
        // SAFETY: works on the live Explorer window handle; every call may fail harmlessly.
        unsafe {
            if pane.visible {
                make_room(hub, ex, rect, scale_of(explorer));
            } else {
                give_back(hub, ex, rect);
            }
        }
    }
    let Some(ph) = pane_hwnd(&hub.app, &pane.label) else {
        return;
    };
    let note = HWND(ph as *mut core::ffi::c_void);
    let show = pane.visible && !iconic && rect.w > 0;
    let mut flags = SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    flags |= if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    let scale = scale_of(explorer);
    let mut r = pane_rect(rect, work, scale);
    if pane.content_h > 0.0 {
        // Only as tall as the notes: a transparent window would swallow clicks meant for the
        // desktop icons beneath it.
        // A long note may reach past the Explorer window, over the desktop icons, so the
        // pane never needs a scroll bar; only the screen's work area limits it.
        let mut want = (pane.content_h.ceil() as i32 + 2).max(1);
        if let Some(a) = work {
            want = want.min((a.y + a.h - r.y).max(1));
        }
        r.h = want;
    }
    let mut after = None;
    if show && restack {
        let own: HashSet<isize> = hub
            .app
            .webview_windows()
            .iter()
            .filter(|(l, _)| l.starts_with(PANE_PREFIX))
            .filter_map(|(_, w)| w.hwnd().ok().map(|h| h.0 as isize))
            .collect();
        // SAFETY: reads the window order.
        after = Some(unsafe { above_explorer(ex, &own) });
    } else {
        flags |= SWP_NOZORDER;
    }
    // SAFETY: asynchronous move: it never waits for the pane's own thread.
    unsafe {
        let _ = SetWindowPos(note, after, r.x, r.y, r.w, r.h, flags);
    }
}

// ---- making room beside Explorer ----------------------------------------------------------

/// Where an Explorer window should go so its pane fits at the right edge of the screen,
/// or None when it already fits (or the screen is too small, then the pane overlays).
/// A maximised window fills the work area less the pane; another keeps its left edge
/// where it can and only loses width.
fn room_target(win: Rect, work: Rect, maximised: bool, scale: f64) -> Option<Rect> {
    let fits = pane_rect(win, Some(work), scale).x >= win.x + win.w;
    if fits && !maximised {
        return None;
    }
    let share = (f64::from(work.w) * PANE_SHARE / (1.0 + PANE_SHARE)).ceil() as i32 + 1;
    let pane_w = share.max((PANE_MIN * scale).round() as i32);
    let right = work.x + work.w - pane_w;
    let min_w = (EXPLORER_MIN * scale).round() as i32;
    let r = if maximised {
        Rect::new(work.x, work.y, right - work.x, work.h)
    } else {
        let x = win.x.min(right - min_w).max(work.x);
        Rect::new(x, win.y, right - x, win.h)
    };
    (r.w >= min_w).then_some(r)
}

/// The invisible resize borders: how far the window rectangle reaches past what is seen.
unsafe fn frame_margins(ex: HWND, seen: Rect) -> (i32, i32, i32, i32) {
    let mut wr = RECT::default();
    // SAFETY: `wr` is a valid RECT.
    if unsafe { GetWindowRect(ex, &mut wr) }.is_err() {
        return (0, 0, 0, 0);
    }
    (
        seen.x - wr.left,
        seen.y - wr.top,
        wr.right - (seen.x + seen.w),
        wr.bottom - (seen.y + seen.h),
    )
}

/// Whether the user is dragging or sizing the window right now (never fight that).
unsafe fn in_move_size(ex: HWND) -> bool {
    let mut gi = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `gi` has its size set; the thread id comes from the live window.
    unsafe {
        let tid = GetWindowThreadProcessId(ex, None);
        GetGUIThreadInfo(tid, &mut gi).is_ok() && (gi.flags.0 & GUI_INMOVESIZE.0) != 0
    }
}

/// Narrows (or un-maximises) an Explorer window whose pane has no room beside it.
unsafe fn make_room(hub: &Hub, ex: HWND, seen: Rect, scale: f64) {
    let key = ex.0 as isize;
    // SAFETY: reads window and monitor information only.
    let (zoomed, areas, moving) =
        unsafe { (IsZoomed(ex).as_bool(), monitor_areas(ex), in_move_size(ex)) };
    let Some((monitor, work)) = areas else { return };
    if moving {
        return;
    }
    let prior = hub.shrunk.lock().ok().and_then(|g| g.get(&key).copied());
    // A second, exact move once the window is no longer maximised.
    if let Some(mut s) = prior.filter(|s| s.verify && !zoomed) {
        s.verify = false;
        if let Ok(mut g) = hub.shrunk.lock() {
            g.insert(key, s);
        }
        if seen != s.target {
            // SAFETY: as above.
            let (l, t, r, b) = unsafe { frame_margins(ex, seen) };
            let w = s.target;
            // SAFETY: asynchronous: a busy Explorer never blocks the watcher.
            unsafe {
                let _ = SetWindowPos(
                    ex,
                    None,
                    w.x - l,
                    w.y - t,
                    w.w + l + r,
                    w.h + t + b,
                    SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
                );
            }
        }
        return;
    }
    let Some(target) = room_target(seen, work, zoomed, scale) else {
        return;
    };
    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: `wp` has its length set.
    if unsafe { GetWindowPlacement(ex, &mut wp) }.is_err() {
        return;
    }
    // The size to give back is the one from before the first narrowing.
    let original = prior.map(|s| s.original).unwrap_or(wp);
    if let Ok(mut g) = hub.shrunk.lock() {
        g.insert(
            key,
            Shrunk {
                original,
                target,
                verify: zoomed,
            },
        );
    }
    if zoomed {
        // A maximised window has no resize borders to measure: estimate them from the
        // frame it shows when maximised, then correct once it has been restored.
        // SAFETY: as above.
        let (l, _, r, b) = unsafe { frame_margins(ex, seen) };
        // Window placements use work-area coordinates.
        let (ox, oy) = (work.x - monitor.x, work.y - monitor.y);
        let mut np = wp;
        np.flags = WPF_ASYNCWINDOWPLACEMENT;
        np.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        np.rcNormalPosition = RECT {
            left: target.x - l - ox,
            top: target.y - oy,
            right: target.x + target.w + r - ox,
            bottom: target.y + target.h + b - oy,
        };
        // SAFETY: asynchronous placement of the live window.
        unsafe {
            let _ = SetWindowPlacement(ex, &np);
        }
    } else {
        // SAFETY: as above.
        let (l, t, r, b) = unsafe { frame_margins(ex, seen) };
        // SAFETY: asynchronous: a busy Explorer never blocks the watcher.
        unsafe {
            let _ = SetWindowPos(
                ex,
                None,
                target.x - l,
                target.y - t,
                target.w + l + r,
                target.h + t + b,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
            );
        }
    }
}

/// Gives a narrowed Explorer window its old size (or maximised state) back once its pane
/// has gone, unless the user has moved or sized it since.
unsafe fn give_back(hub: &Hub, ex: HWND, seen: Rect) {
    let key = ex.0 as isize;
    let Some(s) = hub.shrunk.lock().ok().and_then(|mut g| g.remove(&key)) else {
        return;
    };
    if !near(seen, s.target) {
        return;
    }
    // SAFETY: asynchronous placement of the live window.
    unsafe { restore_placement(ex, s.original) };
}

unsafe fn restore_placement(ex: HWND, original: WINDOWPLACEMENT) {
    let mut wp = original;
    wp.flags = WPF_ASYNCWINDOWPLACEMENT;
    if wp.showCmd != SW_SHOWMAXIMIZED.0 as u32 {
        wp.showCmd = SW_SHOWNOACTIVATE.0 as u32;
    }
    // SAFETY: asynchronous placement of the live window.
    unsafe {
        let _ = SetWindowPlacement(ex, &wp);
    }
}

/// Two outlines within a few pixels of each other.
fn near(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 3
        && (a.y - b.y).abs() <= 3
        && (a.w - b.w).abs() <= 3
        && (a.h - b.h).abs() <= 3
}

/// Gives every narrowed Explorer window back its old size. Called when the app ends.
pub fn give_back_all() {
    let Some(hub) = hub() else { return };
    let all: Vec<(isize, Shrunk)> = hub
        .shrunk
        .lock()
        .map(|mut g| g.drain().collect())
        .unwrap_or_default();
    for (h, s) in all {
        let ex = HWND(h as *mut core::ffi::c_void);
        // SAFETY: reads the outline, then an asynchronous placement; a closed window fails.
        unsafe {
            if visible_bounds(ex).is_some_and(|r| near(r, s.target)) {
                restore_placement(ex, s.original);
            }
        }
    }
}

/// Follows a window: the cheap path that runs for every move or resize event.
fn on_moved(h: isize) {
    if tracked(h) {
        place_pane(h, false);
    }
}

/// Puts the pane back above its window after the window was brought forward.
fn restack(h: isize) {
    place_pane(h, true);
}

fn place_everything(restack: bool) {
    let Some(hub) = hub() else { return };
    let ids: Vec<isize> = hub
        .windows
        .lock()
        .map(|g| g.iter().map(|w| w.hwnd).collect())
        .unwrap_or_default();
    for h in ids {
        place_pane(h, restack);
    }
}

// ---- bringing panes in line with Explorer ---------------------------------------------------

/// Re-evaluates which panes show, hide or close. Runs on a worker thread because
/// building a window on the main thread can deadlock on Windows.
pub fn sync_async() {
    let Some(hub) = hub() else { return };
    let app = hub.app.clone();
    tauri::async_runtime::spawn(async move { sync(&app) });
}

fn build_pane(app: &AppHandle, label: &str) -> bool {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App("pane.html".into()))
        .title("Desk & Folder Notes pane")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .inner_size(PANE_MIN, 600.0)
        .build()
        .is_ok()
}

fn sync(app: &AppHandle) {
    let Some(hub) = hub() else { return };
    let Ok(_guard) = hub.sync_lock.lock() else {
        return;
    };
    let state = app.state::<AppState>();
    // Folders that have at least one note.
    let folders: HashSet<String> = state
        .read_notes(|s| {
            s.notes
                .iter()
                .filter(|n| n.kind == NoteKind::Folder && n.deleted == 0)
                .map(|n| paths::key(&n.path))
                .collect()
        })
        .unwrap_or_default();
    let windows = hub.windows.lock().map(|g| g.clone()).unwrap_or_default();
    let alive: HashSet<isize> = windows.iter().map(|w| w.hwnd).collect();
    for w in &windows {
        let want = w.active.clone().filter(|k| folders.contains(k));
        let existing = hub
            .panes
            .lock()
            .ok()
            .and_then(|p| p.get(&w.hwnd).map(|e| e.label.clone()));
        let mut label = existing.clone().unwrap_or_else(|| pane_label(w.hwnd));
        let Some(key) = want else {
            if let Ok(mut p) = hub.panes.lock()
                && let Some(e) = p.get_mut(&w.hwnd)
            {
                e.visible = false;
            }
            continue;
        };
        if existing.is_none() || app.get_webview_window(&label).is_none() {
            if let Some(spare) = take_spare(app) {
                // The ready-made pane: no waiting for a web view to start.
                label = spare;
                if let Ok(mut p) = hub.panes.lock() {
                    p.insert(
                        w.hwnd,
                        Pane {
                            label: label.clone(),
                            key: String::new(),
                            ready: true,
                            visible: true,
                            content_h: 0.0,
                        },
                    );
                }
            } else {
                label = pane_label(w.hwnd);
                if app.get_webview_window(&label).is_none() && !build_pane(app, &label) {
                    eprintln!("Could not open the notes pane.");
                    continue;
                }
                if let Ok(mut p) = hub.panes.lock() {
                    p.remove(&w.hwnd);
                }
            }
        }
        if let Ok(mut p) = hub.panes.lock() {
            let e = p.entry(w.hwnd).or_insert_with(|| Pane {
                label: label.clone(),
                key: String::new(),
                ready: false,
                visible: true,
                content_h: 0.0,
            });
            let changed = e.key != key;
            e.key = key.clone();
            e.visible = true;
            if changed && e.ready {
                let _ = app.emit_to(&label, "pane-folder", key_to_path(app, &key));
            }
        }
    }
    // Panes of Explorer windows that are gone.
    let gone: Vec<(isize, String)> = hub
        .panes
        .lock()
        .map(|p| {
            p.iter()
                .filter(|(h, _)| !alive.contains(h))
                .map(|(h, e)| (*h, e.label.clone()))
                .collect()
        })
        .unwrap_or_default();
    for (h, label) in gone {
        if let Some(w) = app.get_webview_window(&label) {
            let _ = w.destroy();
        }
        if let Ok(mut p) = hub.panes.lock() {
            p.remove(&h);
        }
    }
    if let Ok(mut g) = hub.shrunk.lock() {
        g.retain(|h, _| alive.contains(h));
    }
    state.flush_notes();
    place_everything(true);
    apply_pending_focus(app);
    if !folders.is_empty() {
        ensure_spare(app);
    }
}

/// Takes the ready-made pane, if it has finished loading.
fn take_spare(app: &AppHandle) -> Option<String> {
    let hub = hub()?;
    let mut s = hub.spare.lock().ok()?;
    if !s.ready {
        return None;
    }
    let label = s.label.take()?;
    s.ready = false;
    app.get_webview_window(&label).map(|_| label)
}

/// Builds the next ready-made pane when there is none.
fn ensure_spare(app: &AppHandle) {
    let Some(hub) = hub() else { return };
    let label = {
        let Ok(mut s) = hub.spare.lock() else { return };
        if s.label.is_some() {
            return;
        }
        s.counter += 1;
        let label = format!("{PANE_PREFIX}spare{}", s.counter);
        s.label = Some(label.clone());
        s.ready = false;
        label
    };
    if !build_pane(app, &label)
        && let Ok(mut s) = hub.spare.lock()
    {
        s.label = None;
    }
}

/// The folder path as the first note of that folder spells it.
fn key_to_path(app: &AppHandle, key: &str) -> String {
    app.state::<AppState>()
        .read_notes(|s| {
            s.folder_strips(key)
                .first()
                .map(|n| n.path.clone())
                .unwrap_or_default()
        })
        .unwrap_or_default()
}

/// What a pane's page needs when it starts.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneInit {
    pub path: String,
    pub focus: Option<String>,
}

/// The pane's page has loaded: it may be shown now.
pub fn pane_ready(app: &AppHandle, label: &str) -> PaneInit {
    let none = PaneInit {
        path: String::new(),
        focus: None,
    };
    let Some(hub) = hub() else { return none };
    if let Ok(mut s) = hub.spare.lock()
        && s.label.as_deref() == Some(label)
    {
        s.ready = true;
        return none;
    }
    let mut explorer = None;
    let mut key = String::new();
    if let Ok(mut p) = hub.panes.lock() {
        for (h, e) in p.iter_mut() {
            if e.label == label {
                e.ready = true;
                explorer = Some(*h);
                key = e.key.clone();
            }
        }
    }
    let Some(explorer) = explorer else {
        return none;
    };
    place_pane(explorer, true);
    let path = key_to_path(app, &key);
    let focus = hub
        .focus
        .lock()
        .ok()
        .and_then(|f| f.clone())
        .filter(|(_, t)| t.elapsed().as_millis() < FOCUS_MS)
        .map(|(id, _)| id);
    if focus.is_some() {
        apply_pending_focus(app);
    }
    PaneInit { path, focus: None }
}

/// The pane's page reports how tall its strips are (physical px); the pane fits that height.
pub fn pane_content(label: &str, height: f64) {
    let Some(hub) = hub() else { return };
    if !height.is_finite() || height <= 0.0 {
        return;
    }
    let mut explorer = None;
    if let Ok(mut p) = hub.panes.lock() {
        for (h, e) in p.iter_mut() {
            if e.label == label && (e.content_h - height).abs() >= 0.5 {
                e.content_h = height;
                explorer = Some(*h);
            }
        }
    }
    if let Some(h) = explorer {
        place_pane(h, false);
    }
}

/// Asks for the keyboard focus for a note that is about to appear in a pane.
pub fn focus_note(id: &str) {
    if let Some(hub) = hub()
        && let Ok(mut f) = hub.focus.lock()
    {
        *f = Some((id.to_string(), std::time::Instant::now()));
    }
}

/// Brings `target` to the foreground with the keyboard focus. Windows normally refuses a
/// background process; sharing the input state of the current foreground thread lets it through.
///
/// # Safety
/// `target` must be a window handle (a stale one only makes the calls fail).
pub(crate) unsafe fn force_foreground(target: HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId,
    };
    // SAFETY: plain Win32 calls on window handles; every failure is ignored.
    unsafe {
        let fg = GetForegroundWindow();
        let me = GetCurrentThreadId();
        let theirs = if fg.0.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        let target_thread = GetWindowThreadProcessId(target, None);
        let attach_fg = theirs != 0 && theirs != me;
        let attach_target = target_thread != 0 && target_thread != me && target_thread != theirs;
        if attach_fg {
            let _ = AttachThreadInput(me, theirs, true);
        }
        if attach_target {
            let _ = AttachThreadInput(me, target_thread, true);
        }
        let _ = BringWindowToTop(target);
        let _ = SetForegroundWindow(target);
        let _ = SetFocus(Some(target));
        if attach_target {
            let _ = AttachThreadInput(me, target_thread, false);
        }
        if attach_fg {
            let _ = AttachThreadInput(me, theirs, false);
        }
    }
}

/// Puts `target` directly above the desktop (Progman and its WorkerW layers), below every
/// other window. `HWND_BOTTOM` would hide it behind the desktop itself.
///
/// # Safety
/// `target` must be a window handle (a stale one only makes the calls fail).
pub(crate) unsafe fn place_above_desktop(target: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GW_HWNDPREV, GetClassNameW, GetWindow, SWP_NOMOVE, SWP_NOSIZE,
    };
    let is_desktop = |h: HWND| {
        let mut buf = [0u16; 32];
        // SAFETY: the buffer outlives the call.
        let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
        let name = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        name == "Progman" || name == "WorkerW"
    };
    // SAFETY: plain Win32 calls on window handles; every failure is ignored.
    unsafe {
        let Ok(mut floor) = FindWindowW(w!("Progman"), PCWSTR::null()) else {
            return;
        };
        while let Ok(prev) = GetWindow(floor, GW_HWNDPREV) {
            if prev.0.is_null() || !is_desktop(prev) {
                break;
            }
            floor = prev;
        }
        let Ok(above) = GetWindow(floor, GW_HWNDPREV) else {
            return;
        };
        if above.0.is_null() || above == target {
            return;
        }
        let _ = SetWindowPos(
            target,
            Some(above),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Hands the keyboard focus to the pending note, once its pane is on screen.
fn apply_pending_focus(app: &AppHandle) {
    let Some(hub) = hub() else { return };
    let pending = hub.focus.lock().ok().and_then(|f| f.clone());
    let Some((id, when)) = pending else { return };
    if when.elapsed().as_millis() >= FOCUS_MS {
        if let Ok(mut f) = hub.focus.lock() {
            *f = None;
        }
        return;
    }
    let key = app
        .state::<AppState>()
        .read_notes(|s| s.get(&id).map(|n| paths::key(&n.path)))
        .ok()
        .flatten();
    let Some(key) = key else { return };
    let label = hub.panes.lock().ok().and_then(|p| {
        p.values()
            .find(|e| e.key == key && e.visible && e.ready)
            .map(|e| e.label.clone())
    });
    let Some(label) = label else { return };
    if let Some(h) = pane_hwnd(app, &label) {
        // SAFETY: asks Windows to focus the pane; it may refuse, which is fine.
        unsafe { force_foreground(HWND(h as *mut core::ffi::c_void)) };
    }
    let _ = app.emit_to(&label, "pane-focus", id);
    if let Ok(mut f) = hub.focus.lock() {
        *f = None;
    }
}

// ---- facts for the rest of the app -------------------------------------------------------------

/// Whether an Explorer window has this folder open in any tab.
pub fn is_open(folder: &str) -> bool {
    let Some(hub) = hub() else { return false };
    let key = paths::key(folder);
    hub.windows
        .lock()
        .is_ok_and(|w| w.iter().any(|x| x.tabs.contains(&key)))
}

/// Opens the folder in Explorer.
pub fn open_folder(folder: &str) {
    let wide: Vec<u16> = folder.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_sits_beside_the_window() {
        let win = Rect::new(100, 50, 1000, 600);
        let work = Some(Rect::new(0, 0, 1920, 1040));
        assert_eq!(pane_rect(win, work, 1.0), Rect::new(1100, 50, 220, 600));
        let wide = Rect::new(100, 50, 2000, 600);
        let work4k = Some(Rect::new(0, 0, 3840, 2100));
        assert_eq!(pane_rect(wide, work4k, 1.0).w, 300);
    }

    #[test]
    fn pane_moves_inside_when_there_is_no_room() {
        let win = Rect::new(0, 0, 1920, 1040);
        let work = Some(Rect::new(0, 0, 1920, 1040));
        assert_eq!(pane_rect(win, work, 1.0), Rect::new(1632, 128, 288, 912));
        assert_eq!(pane_rect(win, work, 1.5), Rect::new(1590, 192, 330, 848));
    }

    #[test]
    fn maximised_window_leaves_room_for_the_pane() {
        let work = Rect::new(0, 0, 1920, 1040);
        let t = room_target(work, work, true, 1.0).unwrap();
        assert_eq!((t.x, t.y, t.h), (0, 0, 1040));
        // The pane now fits beside the narrowed window, inside the screen.
        let p = pane_rect(t, Some(work), 1.0);
        assert!(p.x >= t.x + t.w && p.x + p.w <= 1920);
        assert!(t.w >= 1600);
    }

    #[test]
    fn window_with_room_is_left_alone() {
        let work = Rect::new(0, 0, 1920, 1040);
        assert_eq!(
            room_target(Rect::new(100, 50, 1000, 600), work, false, 1.0),
            None
        );
    }

    #[test]
    fn window_at_the_right_edge_only_loses_width() {
        let work = Rect::new(0, 0, 1920, 1040);
        let t = room_target(Rect::new(800, 50, 1120, 700), work, false, 1.0).unwrap();
        assert_eq!((t.x, t.y, t.h), (800, 50, 700));
        let p = pane_rect(t, Some(work), 1.0);
        assert!(p.x >= t.x + t.w && p.x + p.w <= 1920);
    }

    #[test]
    fn narrow_window_moves_left_instead_of_going_below_the_minimum() {
        let work = Rect::new(0, 0, 1920, 1040);
        let t = room_target(Rect::new(1500, 50, 420, 700), work, false, 1.0).unwrap();
        assert_eq!(t.w, 640);
        assert!(t.x < 1500);
    }

    #[test]
    fn too_small_a_screen_keeps_the_overlay() {
        let work = Rect::new(0, 0, 800, 600);
        assert_eq!(room_target(work, work, true, 1.0), None);
        // At 200 % the minimum width doubles as well.
        let work = Rect::new(0, 0, 1500, 900);
        assert_eq!(room_target(work, work, true, 2.0), None);
    }

    #[test]
    fn outlines_a_few_pixels_apart_count_as_the_same() {
        assert!(near(Rect::new(0, 0, 100, 100), Rect::new(2, 1, 98, 103)));
        assert!(!near(Rect::new(0, 0, 100, 100), Rect::new(10, 0, 100, 100)));
    }

    #[test]
    fn pane_width_follows_the_scale() {
        let win = Rect::new(0, 0, 800, 600);
        assert_eq!(pane_rect(win, None, 2.0).w, 440);
    }
}
