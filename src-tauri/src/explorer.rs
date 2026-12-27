//! The notes pane of Explorer folder windows.
//!
//! A small watcher thread listens to Windows accessibility events: it learns when an Explorer
//! window appears, closes, changes folder or tab, moves, resizes or is minimised. Each Explorer
//! window whose visible folder has notes gets one transparent pane docked at its right edge,
//! which shows that folder's notes as horizontal strips (see `pane.ts`).
//!
//! Three threads take part, and none of them waits for the one that runs the windows while it
//! holds a lock:
//! - the watcher looks at Explorer and moves the panes along with it,
//! - the pane worker decides which pane shows which folder, and builds panes,
//! - the window thread shows them and gives them the keyboard.

use crate::foreground::{CABINET, bring_forward, class_name};
use crate::geometry::Rect;
use crate::looks::Looks;
use crate::notes::{Note, NoteKind};
use crate::paths;
use crate::state::AppState;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IServiceProvider,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellWindows, IWebBrowser2, ShellExecuteW, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GA_ROOT, GW_HWNDPREV, GWL_EXSTYLE, GetAncestor,
    GetForegroundWindow, GetMessageW, GetParent, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, HWND_TOP, IsIconic, KillTimer, MSG, PostThreadMessageW,
    SW_SHOWNORMAL, SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetTimer, SetWindowPos, TranslateMessage, WM_APP, WS_EX_TOPMOST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUI_INMOVESIZE, GUITHREADINFO, GetGUIThreadInfo, GetWindowPlacement, IsZoomed,
    SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SetWindowPlacement, WINDOWPLACEMENT,
    WPF_ASYNCWINDOWPLACEMENT,
};
use windows::core::{Interface, PCWSTR, w};

const PANE_PREFIX: &str = "pane-";
/// Pane width as a share of the Explorer window, and its least width in logical pixels.
const PANE_SHARE: f64 = 0.15;
const PANE_MIN: f64 = 220.0;
/// In overlay mode (no room beside the window) the pane starts this far (logical px) below the
/// window top, so Explorer's title bar, tabs, caption buttons and search box stay uncovered.
const OVERLAY_TOP: f64 = 128.0;
/// Explorer is never narrowed below this width (logical px) to make room for the pane.
const EXPLORER_MIN: f64 = 640.0;
/// How long a request to give a new strip the keyboard stays valid.
const FOCUS_FOR: Duration = Duration::from_secs(8);
/// A hidden pane is shown once its page has drawn the folder's notes, or after this time.
const DRAW_FOR: Duration = Duration::from_millis(400);
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const WINEVENT_OUTOFCONTEXT: u32 = 0;
/// Message that wakes the watcher: look at Explorer now.
const WM_LOOK: u32 = WM_APP + 1;
/// SID_STopLevelBrowser: asks a shell window for the browser of its active tab.
const SID_TOP_LEVEL_BROWSER: windows::core::GUID =
    windows::core::GUID::from_u128(0x4c96be40_915c_11cf_99d3_00aa004ae837);

/// One Explorer window as last seen.
#[derive(Debug, Clone, PartialEq)]
struct ExWin {
    hwnd: isize,
    pid: u32,
    /// Key of the folder in the visible tab (None for This PC and other virtual folders).
    active: Option<String>,
    /// Explorer has said what the visible tab shows, be it a folder or a virtual one.
    known: bool,
    /// Keys of the folders of every tab.
    tabs: Vec<String>,
    rect: Rect,
    iconic: bool,
}

impl ExWin {
    /// Same window at the same folder; where it is on the screen does not matter.
    fn same_place(&self, other: &Self) -> bool {
        self.hwnd == other.hwnd
            && self.active == other.active
            && self.tabs == other.tabs
            && self.iconic == other.iconic
    }
}

/// One tab as Explorer describes it.
#[derive(Debug, Clone, Default, PartialEq)]
struct Tab {
    /// Key of its folder, if it shows one.
    key: Option<String>,
    /// It has a name: a tab without folder and name has not finished opening.
    named: bool,
    /// Whether it is the tab on screen (None when Explorer does not tell).
    front: Option<bool>,
}

/// The tab on screen: the one in front, or the only one there is.
fn tab_on_screen(tabs: &[Tab]) -> Option<&Tab> {
    match tabs {
        [only] if only.front.is_none() => Some(only),
        _ => tabs.iter().find(|t| t.front == Some(true)),
    }
}

/// The pane of one Explorer window.
#[derive(Debug, Clone)]
struct Pane {
    label: String,
    /// Its window (0 while that is still being built).
    hwnd: isize,
    /// Folder key whose notes the pane shows.
    key: String,
    /// The pane's page is loaded.
    ready: bool,
    /// The window's visible tab has notes.
    visible: bool,
    /// The pane is on screen.
    shown: bool,
    /// A hidden pane has been told to draw this folder's notes; it is shown when that is done.
    drawing: Option<Instant>,
    /// Height of the strips in physical px (0 until the page reports it). The pane is only this
    /// tall, so the desktop below it stays clickable.
    content_h: f64,
}

/// The ready-made pane.
#[derive(Default)]
struct Spare {
    label: Option<String>,
    /// Its window (0 while that is still being built).
    hwnd: isize,
    ready: bool,
    counter: u32,
}

/// A new note that should get the keyboard as soon as its pane is on screen.
#[derive(Debug, Clone)]
struct Focus {
    id: String,
    /// Key of the note's folder.
    key: String,
    asked: Instant,
}

struct Hub {
    app: AppHandle,
    windows: Mutex<Vec<ExWin>>,
    /// Panes by Explorer window.
    panes: Mutex<HashMap<isize, Pane>>,
    focus: Mutex<Option<Focus>>,
    /// A pane built in advance (hidden, page loaded), so a new Explorer window gets its
    /// notes at once instead of after a web view has been created.
    spare: Mutex<Spare>,
    /// Explorer windows narrowed to make room for their pane.
    shrunk: Mutex<HashMap<isize, Shrunk>>,
    /// True when the pane worker has something to do.
    wanted: Mutex<bool>,
    bell: Condvar,
    /// Thread id of the watcher (0 until it runs).
    watcher: AtomicU32,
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

/// Starts the watcher and the pane worker. Safe to call once.
pub fn start(app: AppHandle) {
    let new = Hub {
        app,
        windows: Mutex::new(Vec::new()),
        panes: Mutex::new(HashMap::new()),
        focus: Mutex::new(None),
        spare: Mutex::new(Spare::default()),
        shrunk: Mutex::new(HashMap::new()),
        wanted: Mutex::new(false),
        bell: Condvar::new(),
        watcher: AtomicU32::new(0),
    };
    if HUB.set(new).is_err() {
        return;
    }
    std::thread::spawn(pane_worker);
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
                w.looks = Looks::begin(Instant::now());
            });
            if let Some(hub) = hub() {
                hub.watcher.store(GetCurrentThreadId(), Ordering::Release);
            }
            set_timer();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.hwnd.0.is_null() && msg.message == WM_LOOK {
                    look_soon();
                    continue;
                }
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
    looks: Looks,
    /// The running timer and the moment it is set to.
    timer: usize,
    timer_at: Option<Instant>,
    /// A look is going on. Windows can deliver events and timers in the middle of one.
    looking: bool,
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
            look_soon();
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
                look_soon();
            }
        }
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_NAMECHANGE
            // SAFETY: valid (or just destroyed) window handle from the event.
            if tracked(h) || unsafe { is_explorer_window(hwnd) } =>
        {
            look_soon();
        }
        _ => {}
    }
}

/// Hides the pane of an Explorer window at once (it is shown again by the next placement).
fn hide_pane(explorer: isize) {
    let Some(hub) = hub() else { return };
    let pane = hub.panes.lock().ok().and_then(|mut p| {
        p.get_mut(&explorer).map(|e| {
            e.shown = false;
            e.hwnd
        })
    });
    if let Some(h) = pane {
        hide_window(h);
    }
}

fn hide_window(h: isize) {
    if h == 0 {
        return;
    }
    // SAFETY: asynchronous hide of a window of this app; it never waits for the window's thread.
    unsafe {
        let _ = SetWindowPos(
            HWND(h as *mut core::ffi::c_void),
            None,
            0,
            0,
            0,
            0,
            SWP_HIDEWINDOW
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_ASYNCWINDOWPOS,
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

/// The windows of all panes, the ready-made one included.
fn pane_windows(hub: &Hub) -> HashSet<isize> {
    let mut all: HashSet<isize> = hub
        .panes
        .lock()
        .map(|p| p.values().map(|e| e.hwnd).collect())
        .unwrap_or_default();
    if let Ok(s) = hub.spare.lock()
        && s.label.is_some()
    {
        all.insert(s.hwnd);
    }
    all
}

fn is_pane_window(h: isize) -> bool {
    hub().is_some_and(|hub| pane_windows(hub).contains(&h))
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

/// Something happened to an Explorer window: look at it very soon.
fn look_soon() {
    WATCH.with(|w| w.borrow_mut().looks.event(Instant::now()));
    set_timer();
}

/// Sets the timer to the next look. An earlier look always wins: a long pause that is
/// running must not hold up something that has just happened.
fn set_timer() {
    WATCH.with(|w| {
        let mut w = w.borrow_mut();
        let next = w.looks.next();
        if next == w.timer_at && w.timer != 0 {
            return;
        }
        // SAFETY: a thread timer without a window; `on_timer` runs on this thread.
        unsafe {
            if w.timer != 0 {
                let _ = KillTimer(None, w.timer);
                w.timer = 0;
            }
            if let Some(at) = next {
                let ms = at.saturating_duration_since(Instant::now()).as_millis();
                w.timer = SetTimer(None, 0, ms.clamp(1, 60_000) as u32, Some(on_timer));
            }
        }
        w.timer_at = next;
    });
}

unsafe extern "system" fn on_timer(_hwnd: HWND, _msg: u32, id: usize, _time: u32) {
    // SAFETY: ends the timer that called this.
    unsafe {
        let _ = KillTimer(None, id);
    }
    let busy = WATCH.with(|w| {
        let mut w = w.borrow_mut();
        if w.timer == id {
            w.timer = 0;
            w.timer_at = None;
        }
        w.looking
    });
    if busy {
        // The look that is going on sets the timer again when it is done.
        return;
    }
    // SAFETY: runs on the watcher thread, which has COM started.
    unsafe { refresh() };
}

/// True unless the window in front is an Explorer window that has not said yet where it is.
fn front_is_known(found: &[ExWin]) -> bool {
    // SAFETY: the calls only read window information.
    let top = unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !is_explorer_window(fg) {
            return true;
        }
        let root = GetAncestor(fg, GA_ROOT);
        if root.0.is_null() { fg } else { root }
    };
    found.iter().any(|w| w.hwnd == top.0 as isize && w.known)
}

// ---- looking at Explorer ------------------------------------------------------

/// Reads every Explorer window and its tabs. COM must be started on this thread.
unsafe fn enumerate() -> Vec<ExWin> {
    let mut seen: Vec<(isize, Vec<Tab>)> = Vec::new();
    // SAFETY: COM calls on interfaces owned in this scope.
    unsafe {
        let Ok(shell) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL)
        else {
            return Vec::new();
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
            let tab = Tab {
                key: browser
                    .LocationURL()
                    .ok()
                    .and_then(|u| paths::url_to_path(&u.to_string()))
                    .map(|p| paths::key(&p)),
                named: browser.LocationName().is_ok_and(|n| !n.is_empty()),
                front: is_front_tab(hwnd, &browser),
            };
            let h = hwnd.0 as isize;
            match seen.iter_mut().find(|(w, _)| *w == h) {
                Some((_, tabs)) => tabs.push(tab),
                None => seen.push((h, vec![tab])),
            }
        }
    }
    seen.into_iter()
        .map(|(h, tabs)| {
            let hwnd = HWND(h as *mut core::ffi::c_void);
            let on_screen = tab_on_screen(&tabs);
            let mut pid = 0u32;
            // SAFETY: the calls only read window information.
            let (rect, iconic) = unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                (visible_bounds(hwnd), IsIconic(hwnd).as_bool())
            };
            ExWin {
                hwnd: h,
                pid,
                active: on_screen.and_then(|t| t.key.clone()),
                known: on_screen.is_some_and(|t| t.key.is_some() || t.named),
                tabs: tabs.iter().filter_map(|t| t.key.clone()).collect(),
                rect: rect.unwrap_or(Rect::new(0, 0, 0, 0)),
                iconic,
            }
        })
        .collect()
}

/// Whether `browser` is the tab on screen of its window (None when Explorer does not tell).
/// That is the window's first (topmost) tab window. Background tabs stay "visible" to
/// IsWindowVisible, so the windows themselves are compared.
unsafe fn is_front_tab(window: HWND, browser: &IWebBrowser2) -> Option<bool> {
    // SAFETY: COM calls on a live interface; the others only read window information.
    unsafe {
        let front = FindWindowExW(Some(window), None, w!("ShellTabWindowClass"), None).ok()?;
        let view = browser
            .cast::<IServiceProvider>()
            .ok()?
            .QueryService::<IShellBrowser>(&SID_TOP_LEVEL_BROWSER)
            .ok()?
            .QueryActiveShellView()
            .ok()?
            .GetWindow()
            .ok()?;
        tab_of(view).map(|tab| tab == front.0 as isize)
    }
}

/// The tab window (`ShellTabWindowClass`) that holds a folder view window.
unsafe fn tab_of(view: HWND) -> Option<isize> {
    let mut h = view;
    for _ in 0..8 {
        // SAFETY: the calls only read window information.
        h = unsafe { GetParent(h) }.ok()?;
        if class_name(h) == "ShellTabWindowClass" {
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

/// Looks at Explorer, stores what it saw, and has the panes brought in line with it.
/// Must run on the watcher thread, the only one that looks.
unsafe fn refresh() {
    let Some(hub) = hub() else { return };
    WATCH.with(|w| w.borrow_mut().looking = true);
    // SAFETY: COM is started on the watcher thread.
    let found = unsafe { enumerate() };
    let known = front_is_known(&found);
    let pids: HashSet<u32> = found.iter().map(|w| w.pid).collect();
    let changed = hub.windows.lock().is_ok_and(|mut w| {
        let same = w.len() == found.len() && w.iter().zip(&found).all(|(a, b)| a.same_place(b));
        *w = found;
        !same
    });
    ensure_hooks(&pids);
    let first = WATCH.with(|w| {
        let mut w = w.borrow_mut();
        let first = w.looks.is_first();
        w.looks.looked(Instant::now(), known);
        w.looking = false;
        first
    });
    // The later looks of a series only matter when they find something new.
    if changed || first {
        sync_async();
    }
    set_timer();
}

/// Has the watcher look at Explorer now. A request from the right-click menu can arrive
/// before the watcher has noticed the window it came from.
pub fn look_now() {
    let Some(hub) = hub() else { return };
    let thread = hub.watcher.load(Ordering::Acquire);
    if thread != 0 {
        // SAFETY: posts a plain message to a thread of this program that has a message loop.
        unsafe {
            let _ = PostThreadMessageW(thread, WM_LOOK, WPARAM(0), LPARAM(0));
        }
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
    let pane = hub.panes.lock().ok().and_then(|mut g| {
        let e = g.get_mut(&explorer).filter(|e| e.ready && e.hwnd != 0)?;
        e.shown = e.visible && e.drawing.is_none() && !iconic && rect.w > 0;
        Some(e.clone())
    });
    let Some(pane) = pane else { return };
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
    let show = pane.shown;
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
        // SAFETY: reads the window order.
        after = Some(unsafe { above_explorer(ex, &pane_windows(hub)) });
    } else {
        flags |= SWP_NOZORDER;
    }
    let note = HWND(pane.hwnd as *mut core::ffi::c_void);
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

/// Has the pane worker bring the panes in line with Explorer and the notes. Returns at once;
/// requests that come close together are done in one go.
pub fn sync_async() {
    let Some(hub) = hub() else { return };
    if let Ok(mut g) = hub.wanted.lock() {
        *g = true;
    }
    hub.bell.notify_all();
}

/// The one thread that assigns, builds and removes panes. Building a window waits for the
/// window thread, so that thread cannot do this itself.
fn pane_worker() {
    let Some(hub) = hub() else { return };
    loop {
        let late = first_late(hub);
        let Ok(g) = hub.wanted.lock() else { return };
        let g = match late {
            Some(pause) => hub
                .bell
                .wait_timeout_while(g, pause, |wanted| !*wanted)
                .map(|(g, _)| g)
                .ok(),
            None => hub.bell.wait_while(g, |wanted| !*wanted).ok(),
        };
        let Some(mut g) = g else { return };
        let wanted = std::mem::take(&mut *g);
        drop(g);
        show_late(hub);
        if wanted {
            sync(hub);
        }
    }
}

/// How long until a pane has waited long enough for its page to draw.
fn first_late(hub: &Hub) -> Option<Duration> {
    let panes = hub.panes.lock().ok()?;
    let since = panes.values().filter_map(|e| e.drawing).min()?;
    Some(DRAW_FOR.saturating_sub(since.elapsed()))
}

/// Shows the panes whose page has not answered in time: late is better than never.
fn show_late(hub: &Hub) {
    let late: Vec<isize> = hub
        .panes
        .lock()
        .map(|mut p| {
            p.iter_mut()
                .filter(|(_, e)| e.drawing.is_some_and(|t| t.elapsed() >= DRAW_FOR))
                .map(|(h, e)| {
                    e.drawing = None;
                    *h
                })
                .collect()
        })
        .unwrap_or_default();
    for h in &late {
        place_pane(*h, true);
    }
    if !late.is_empty() {
        apply_focus(hub);
    }
}

/// Builds a hidden pane window; its page reports to `pane_ready` when it has loaded.
fn build_pane(app: &AppHandle, label: &str) -> Option<isize> {
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App("pane.html".into()))
        .title("Desk & Folder Notes pane")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .visible(false)
        .inner_size(PANE_MIN, 600.0)
        .build();
    let handle = built.map_err(|e| e.to_string()).and_then(|w| {
        // Asked for once and kept: the question goes to the window thread and back.
        w.hwnd().map_err(|e| e.to_string())
    });
    match handle {
        Ok(h) => Some(h.0 as isize),
        Err(e) => {
            eprintln!("Could not open the notes pane: {e}");
            None
        }
    }
}

/// What a pane's page draws: the notes of one folder, or nothing.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneFolder {
    /// Counts up. News can overtake an answer on its way to the page, which goes by this.
    pub turn: u64,
    pub path: String,
    pub strips: Vec<Note>,
}

impl PaneFolder {
    fn nothing() -> Self {
        static TURN: AtomicU64 = AtomicU64::new(1);
        Self {
            turn: TURN.fetch_add(1, Ordering::Relaxed),
            ..Self::default()
        }
    }

    /// The notes of the folder with this key.
    fn of(app: &AppHandle, key: &str) -> Self {
        // Numbered before the notes are read: a higher number never holds older notes.
        let mut folder = Self::nothing();
        folder.strips = app
            .state::<AppState>()
            .read_notes(|s| s.folder_strips(key).into_iter().cloned().collect())
            .unwrap_or_default();
        if let Some(n) = folder.strips.first() {
            folder.path.clone_from(&n.path);
        }
        folder
    }
}

/// Tells the panes of a folder that its notes changed. `except` is the pane that made the
/// change itself.
pub fn strips_changed(folder: &str, except: Option<&str>) {
    tell_panes(Some(&paths::key(folder)), except);
}

/// Tells every pane that the notes may have changed.
pub fn all_strips_changed() {
    tell_panes(None, None);
}

fn tell_panes(key: Option<&str>, except: Option<&str>) {
    let Some(hub) = hub() else { return };
    let panes: Vec<(String, String)> = hub
        .panes
        .lock()
        .map(|p| {
            p.values()
                .filter(|e| e.ready && !e.key.is_empty())
                .filter(|e| key.is_none_or(|k| e.key == k) && Some(e.label.as_str()) != except)
                .map(|e| (e.label.clone(), e.key.clone()))
                .collect()
        })
        .unwrap_or_default();
    for (label, key) in panes {
        let _ = hub
            .app
            .emit_to(&label, "pane-folder", PaneFolder::of(&hub.app, &key));
    }
}

fn sync(hub: &Hub) {
    let app = &hub.app;
    // Folders that have at least one note.
    let folders: HashSet<String> = app
        .state::<AppState>()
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
    // First the windows that are gone: one of their panes can serve the next window.
    retire_panes(hub, &alive);
    // A window that has not said yet where it is keeps its pane as it was for the moment.
    for w in windows.iter().filter(|w| w.known) {
        let Some(key) = w.active.as_ref().filter(|k| folders.contains(*k)) else {
            // No notes here: the pane goes.
            let left = hub.panes.lock().ok().and_then(|mut p| {
                let e = p.get_mut(&w.hwnd)?;
                std::mem::take(&mut e.visible).then(|| e.label.clone())
            });
            if let Some(label) = left {
                let _ = app.emit_to(&label, "pane-left", ());
            }
            continue;
        };
        let missing = hub.panes.lock().is_ok_and(|p| !p.contains_key(&w.hwnd));
        if missing && !give_pane(hub, w.hwnd) {
            continue;
        }
        let tell = hub.panes.lock().ok().and_then(|mut p| {
            let e = p.get_mut(&w.hwnd)?;
            e.visible = true;
            if e.key == *key {
                return None;
            }
            e.key.clone_from(key);
            if !e.shown {
                // Not on screen yet: it appears once these notes are drawn, not the old ones.
                e.drawing = Some(Instant::now());
                e.content_h = 0.0;
            }
            e.ready.then(|| e.label.clone())
        });
        if let Some(label) = tell {
            // The pane takes its place first, so the page is drawn at the right width.
            place_pane(w.hwnd, true);
            let _ = app.emit_to(&label, "pane-folder", PaneFolder::of(app, key));
        }
    }
    place_everything(true);
    apply_focus(hub);
    ensure_spare(hub);
}

/// Takes away the panes of Explorer windows that are gone. One is kept as the ready-made
/// pane when there is none: loading a new web view for every window takes far longer.
fn retire_panes(hub: &Hub, alive: &HashSet<isize>) {
    let gone: Vec<Pane> = hub
        .panes
        .lock()
        .map(|mut p| {
            let keys: Vec<isize> = p.keys().copied().filter(|h| !alive.contains(h)).collect();
            keys.iter().filter_map(|h| p.remove(h)).collect()
        })
        .unwrap_or_default();
    for pane in gone {
        hide_window(pane.hwnd);
        let keep = pane.ready
            && hub.spare.lock().is_ok_and(|mut s| {
                let free = s.label.is_none();
                if free {
                    s.label = Some(pane.label.clone());
                    s.hwnd = pane.hwnd;
                    s.ready = true;
                }
                free
            });
        if keep {
            let _ = hub
                .app
                .emit_to(&pane.label, "pane-folder", PaneFolder::nothing());
        } else if let Some(w) = hub.app.get_webview_window(&pane.label) {
            let _ = w.destroy();
        }
    }
    if let Ok(mut g) = hub.shrunk.lock() {
        g.retain(|h, _| alive.contains(h));
    }
}

fn new_pane(label: String, hwnd: isize, ready: bool) -> Pane {
    Pane {
        label,
        hwnd,
        key: String::new(),
        ready,
        visible: false,
        shown: false,
        drawing: None,
        content_h: 0.0,
    }
}

fn next_label(hub: &Hub) -> Option<String> {
    let mut s = hub.spare.lock().ok()?;
    s.counter += 1;
    Some(format!("{PANE_PREFIX}{}", s.counter))
}

/// Gives an Explorer window its pane: the ready-made one, or else a new one.
fn give_pane(hub: &Hub, explorer: isize) -> bool {
    let label = {
        // The pane changes hands while the list is locked, and a new one is listed before it
        // is built: its page can report at any moment and must be found.
        let Ok(mut panes) = hub.panes.lock() else {
            return false;
        };
        if let Some(pane) = take_spare(hub) {
            panes.insert(explorer, pane);
            return true;
        }
        let Some(label) = next_label(hub) else {
            return false;
        };
        panes.insert(explorer, new_pane(label.clone(), 0, false));
        label
    };
    let built = build_pane(&hub.app, &label);
    let Ok(mut panes) = hub.panes.lock() else {
        return false;
    };
    match (built, panes.get_mut(&explorer)) {
        (Some(h), Some(pane)) => {
            pane.hwnd = h;
            true
        }
        _ => {
            panes.remove(&explorer);
            false
        }
    }
}

/// Takes the ready-made pane. While its page is still loading it is taken as well: it will be
/// ready before a new one could be.
fn take_spare(hub: &Hub) -> Option<Pane> {
    let mut s = hub.spare.lock().ok()?;
    if s.hwnd == 0 {
        return None;
    }
    let label = s.label.take()?;
    let pane = new_pane(label, s.hwnd, s.ready);
    s.hwnd = 0;
    s.ready = false;
    Some(pane)
}

/// Builds the next ready-made pane when there is none.
fn ensure_spare(hub: &Hub) {
    if hub.spare.lock().is_ok_and(|s| s.label.is_some()) {
        return;
    }
    let Some(label) = next_label(hub) else { return };
    // Its page may load before `build_pane` returns, so its name is known beforehand.
    if let Ok(mut s) = hub.spare.lock() {
        s.label = Some(label.clone());
        s.hwnd = 0;
        s.ready = false;
    }
    let built = build_pane(&hub.app, &label);
    if let Ok(mut s) = hub.spare.lock() {
        match built {
            Some(h) => s.hwnd = h,
            None => s.label = None,
        }
    }
}

/// The pane's page has loaded. Returns what it has to draw.
pub fn pane_ready(label: &str) -> PaneFolder {
    let Some(hub) = hub() else {
        return PaneFolder::nothing();
    };
    if let Ok(mut s) = hub.spare.lock()
        && s.label.as_deref() == Some(label)
    {
        s.ready = true;
        return PaneFolder::nothing();
    }
    let mine = hub.panes.lock().ok().and_then(|mut p| {
        let (h, e) = p.iter_mut().find(|(_, e)| e.label == label)?;
        e.ready = true;
        e.drawing = (!e.shown).then(Instant::now);
        Some((*h, e.key.clone()))
    });
    let Some((explorer, key)) = mine else {
        return PaneFolder::nothing();
    };
    // It takes its place first, so the page is drawn at the right width.
    place_pane(explorer, true);
    // The worker shows the pane even if its page never reports.
    sync_async();
    PaneFolder::of(&hub.app, &key)
}

/// The pane's page has drawn the notes of `path`; its strips are `height` physical px tall.
/// The pane fits that height.
pub fn pane_drawn(label: &str, path: &str, height: f64) {
    let Some(hub) = hub() else { return };
    if !height.is_finite() || height <= 0.0 {
        return;
    }
    let key = paths::key(path);
    let Ok(mut panes) = hub.panes.lock() else {
        return;
    };
    let Some((&explorer, e)) = panes.iter_mut().find(|(_, e)| e.label == label) else {
        return;
    };
    if e.key != key {
        // The pane has gone on to another folder meanwhile. The page has been told, or it is
        // now.
        let key = e.key.clone();
        drop(panes);
        let _ = hub
            .app
            .emit_to(label, "pane-folder", PaneFolder::of(&hub.app, &key));
        return;
    }
    let first = e.drawing.take().is_some();
    let other = (e.content_h - height).abs() >= 0.5;
    e.content_h = height;
    drop(panes);
    if first || other {
        place_pane(explorer, first);
    }
    if first {
        apply_focus(hub);
    }
}

/// Asks for the keyboard for a new note of a folder. Ask before the note is announced: whoever
/// brings its pane on screen then hands the keyboard over as well.
pub fn focus_note(note: &Note) {
    if let Some(hub) = hub()
        && let Ok(mut f) = hub.focus.lock()
    {
        *f = Some(Focus {
            id: note.id.clone(),
            key: paths::key(&note.path),
            asked: Instant::now(),
        });
    }
}

/// Gives the keyboard to the note that waits for it, once its pane is on screen.
fn apply_focus(hub: &Hub) {
    let Some(wish) = hub.focus.lock().ok().and_then(|f| f.clone()) else {
        return;
    };
    let late = wish.asked.elapsed() >= FOCUS_FOR;
    let pane = hub.panes.lock().ok().and_then(|p| {
        // The same folder can be open twice: the window in front is the one that was clicked.
        let mut fits: Vec<(&isize, &Pane)> = p
            .iter()
            .filter(|(_, e)| e.key == wish.key && e.ready && e.shown && e.hwnd != 0)
            .collect();
        // SAFETY: only reads which window is in front.
        let front = unsafe { GetForegroundWindow() }.0 as isize;
        fits.sort_by_key(|(h, e)| **h != front && e.hwnd != front);
        fits.first().map(|(_, e)| (e.label.clone(), e.hwnd))
    });
    if pane.is_none() && !late {
        return;
    }
    // Whoever takes the wish away fulfils it; nobody else does so again.
    let mine = hub.focus.lock().is_ok_and(|mut f| {
        let same = f.as_ref().is_some_and(|w| w.id == wish.id);
        if same {
            *f = None;
        }
        same
    });
    let Some((label, hwnd)) = pane.filter(|_| mine && !late) else {
        return;
    };
    give_keyboard(&hub.app, &label, hwnd);
    let _ = hub.app.emit_to(&label, "pane-focus", wish.id);
}

/// Brings a window of this program to the front and puts the keyboard into its page.
/// Can be called from any thread; the work is done on the window thread.
pub fn give_keyboard(app: &AppHandle, label: &str, hwnd: isize) {
    let Some(window) = app.get_webview_window(label) else {
        return;
    };
    let _ = app.run_on_main_thread(move || {
        bring_forward(HWND(hwnd as *mut core::ffi::c_void));
        let page: &tauri::Webview = window.as_ref();
        let _ = page.set_focus();
    });
}

// ---- facts for the rest of the app -------------------------------------------------------------

/// Whether a window (by its label) is a pane.
pub fn is_pane(label: &str) -> bool {
    label.starts_with(PANE_PREFIX)
}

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

    fn tab(key: &str, front: Option<bool>) -> Tab {
        Tab {
            key: (!key.is_empty()).then(|| key.to_string()),
            named: true,
            front,
        }
    }

    #[test]
    fn the_tab_on_screen_is_the_one_in_front() {
        let tabs = [
            tab("a", Some(false)),
            tab("b", Some(true)),
            tab("c", Some(false)),
        ];
        assert_eq!(
            tab_on_screen(&tabs).and_then(|t| t.key.clone()),
            Some("b".into())
        );
        // A single tab is on screen even while Explorer cannot tell yet.
        assert!(tab_on_screen(&[tab("a", None)]).is_some());
        // With more tabs a guess could show the notes of the wrong folder.
        assert!(tab_on_screen(&[tab("a", None), tab("b", Some(false))]).is_none());
        assert!(tab_on_screen(&[]).is_none());
    }

    #[test]
    fn moving_a_window_does_not_count_as_another_place() {
        let win = ExWin {
            hwnd: 1,
            pid: 2,
            active: Some("e:\\files".into()),
            known: true,
            tabs: vec!["e:\\files".into()],
            rect: Rect::new(0, 0, 800, 600),
            iconic: false,
        };
        let moved = ExWin {
            rect: Rect::new(50, 40, 900, 700),
            ..win.clone()
        };
        assert!(win.same_place(&moved));
        let other = ExWin {
            active: None,
            ..win.clone()
        };
        assert!(!win.same_place(&other));
    }

    #[test]
    fn pane_width_follows_the_scale() {
        let win = Rect::new(0, 0, 800, 600);
        assert_eq!(pane_rect(win, None, 2.0).w, 440);
    }
}
