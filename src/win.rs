//! Windows on screen, the keyboard and the mouse, and pictures of the screen.

use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetLastInputInfo, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, LASTINPUTINFO, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GUITHREADINFO, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetGUIThreadInfo, GetSystemMetrics, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    IsChild, IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetForegroundWindow, WM_NULL,
    WindowFromPoint,
};
use windows::core::BOOL;

pub const PANE: &str = "Desk & Folder Notes pane";
pub const NOTE: &str = "Desk & Folder Notes";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn grown(self, by: i32) -> Self {
        Self {
            x: self.x - by,
            y: self.y - by,
            w: self.w + 2 * by,
            h: self.h + 2 * by,
        }
    }
    pub fn with(self, o: Self) -> Self {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Self {
            x,
            y,
            w: (self.x + self.w).max(o.x + o.w) - x,
            h: (self.y + self.h).max(o.y + o.h) - y,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Win {
    pub h: isize,
    pub class: String,
    pub title: String,
    pub area: Area,
}

pub fn hwnd(h: isize) -> HWND {
    HWND(h as *mut core::ffi::c_void)
}

fn all_handles() -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the vector below, alive during the enumeration.
        unsafe { (*(l.0 as *mut Vec<isize>)).push(h.0 as isize) };
        true.into()
    }
    let mut list: Vec<isize> = Vec::with_capacity(512);
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

pub fn pid_of(h: isize) -> u32 {
    let mut pid = 0;
    // SAFETY: reads window information.
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    pid
}

pub fn class_of(h: isize) -> String {
    let mut b = [0u16; 128];
    // SAFETY: reads window information.
    let n = unsafe { GetClassNameW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn title_of(h: isize) -> String {
    let mut b = [0u16; 256];
    // SAFETY: reads window information.
    let n = unsafe { GetWindowTextW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn area_of(h: isize) -> Area {
    let mut r = RECT::default();
    // SAFETY: reads window information.
    unsafe {
        let _ = GetWindowRect(hwnd(h), &mut r);
    }
    Area {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    }
}

pub fn on_screen(h: isize) -> bool {
    // SAFETY: reads window information.
    unsafe {
        if !IsWindowVisible(hwnd(h)).as_bool() {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd(h),
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        cloaked == 0
    }
}

fn describe(h: isize) -> Win {
    Win {
        h,
        class: class_of(h),
        title: title_of(h),
        area: area_of(h),
    }
}

/// Visible top-level windows, of one process or of all.
pub fn visible(pid: Option<u32>) -> Vec<Win> {
    all_handles()
        .into_iter()
        .filter(|h| pid.is_none_or(|p| pid_of(*h) == p) && on_screen(*h))
        .map(describe)
        .filter(|w| w.area.w > 0 && w.area.h > 0)
        .collect()
}

/// Every top-level window of a process, hidden ones included.
pub fn count(pid: u32) -> usize {
    all_handles()
        .into_iter()
        .filter(|h| pid_of(*h) == pid)
        .count()
}

pub fn panes(pid: u32) -> Vec<Win> {
    let mut list = visible(Some(pid));
    list.retain(|w| w.title == PANE);
    list
}

pub fn pane(pid: u32) -> Option<Win> {
    panes(pid).into_iter().next()
}

pub fn notes(pid: u32) -> Vec<Win> {
    visible(Some(pid))
        .into_iter()
        .filter(|w| w.title == NOTE && w.class != "#32768")
        .collect()
}

pub fn front() -> isize {
    // SAFETY: reads window information.
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn front_is(pid: u32) -> bool {
    let h = front();
    h != 0 && pid_of(h) == pid
}

/// The page of the front window, one of process `pid`, has the keyboard: that is, the window
/// that the browser has inside it.
pub fn page_ready(pid: u32) -> bool {
    let h = front();
    if h == 0 || pid_of(h) != pid {
        return false;
    }
    let mut gi = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: only reads; the structure has its size set.
    unsafe {
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(hwnd(h), None), &mut gi);
        IsChild(hwnd(h), gi.hwndFocus).as_bool() && pid_of(gi.hwndFocus.0 as isize) != pid
    }
}

/// Waits until `f` gives something; also says how long that took.
pub fn wait<T>(limit: Duration, mut f: impl FnMut() -> Option<T>) -> Option<(T, Duration)> {
    let t0 = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some((v, t0.elapsed()));
        }
        if t0.elapsed() > limit {
            return None;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// How long the window's thread takes to answer (None: no answer within 5 s).
pub fn answer_time(h: isize) -> Option<Duration> {
    let t0 = Instant::now();
    // SAFETY: an empty message with a time limit.
    let r = unsafe {
        SendMessageTimeoutW(
            hwnd(h),
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            5000,
            None,
        )
    };
    (r.0 != 0).then(|| t0.elapsed())
}

// ---- keyboard and mouse -----------------------------------------------------------------------

/// Time (ms since Windows started) of the last input made here.
static OWN: AtomicI64 = AtomicI64::new(0);

fn send(inputs: &[INPUT]) {
    // SAFETY: well-formed input records.
    unsafe {
        SendInput(inputs, size_of::<INPUT>() as i32);
        OWN.store(i64::from(GetTickCount()), Ordering::Relaxed);
    }
}

fn last_input() -> i64 {
    let mut i = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: fills the structure above.
    unsafe {
        let _ = GetLastInputInfo(&mut i);
    }
    i64::from(i.dwTime)
}

/// Seconds since anybody used the mouse or the keyboard.
pub fn idle() -> f64 {
    // SAFETY: plain call.
    let now = i64::from(unsafe { GetTickCount() });
    (now - last_input()) as f64 / 1000.0
}

/// The screen is locked: nothing can be typed or clicked.
pub fn locked() -> bool {
    // SAFETY: opens and closes the desktop that receives input.
    unsafe {
        OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
            .map(|d| {
                let _ = CloseDesktop(d);
            })
            .is_err()
    }
}

/// Somebody else than this program has used the mouse or the keyboard.
pub fn touched() -> bool {
    last_input() - OWN.load(Ordering::Relaxed) > 80
}

/// From now on only newer input counts as somebody else's.
pub fn mark_own() {
    // SAFETY: plain call.
    OWN.store(i64::from(unsafe { GetTickCount() }), Ordering::Relaxed);
}

fn keyboard(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(dx: i32, dy: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn key(vk: VIRTUAL_KEY) {
    send(&[
        keyboard(vk.0, 0, KEYBD_EVENT_FLAGS(0)),
        keyboard(vk.0, 0, KEYEVENTF_KEYUP),
    ]);
}

/// Types text while process `pid` has the keyboard; gives the number of characters typed.
pub fn type_text(pid: u32, text: &str, every: Duration) -> usize {
    let mut n = 0;
    for unit in text.encode_utf16() {
        if !front_is(pid) || touched() {
            break;
        }
        send(&[
            keyboard(0, unit, KEYEVENTF_UNICODE),
            keyboard(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
        ]);
        n += 1;
        std::thread::sleep(every);
    }
    n
}

pub fn move_to(x: i32, y: i32) {
    // SAFETY: reads the size of the screens.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
        )
    };
    let scale = |v: i32, from: i32, size: i32| {
        ((i64::from(v - from) * 65535 + i64::from(size) / 2) / i64::from(size - 1)) as i32
    };
    send(&[mouse(
        scale(x, vx, vw),
        scale(y, vy, vh),
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
    )]);
}

pub fn left(down: bool) {
    let f = if down {
        MOUSEEVENTF_LEFTDOWN
    } else {
        MOUSEEVENTF_LEFTUP
    };
    send(&[mouse(0, 0, f)]);
}

pub fn left_click() {
    left(true);
    std::thread::sleep(Duration::from_millis(30));
    left(false);
}

pub fn right_click() {
    send(&[mouse(0, 0, MOUSEEVENTF_RIGHTDOWN)]);
    std::thread::sleep(Duration::from_millis(40));
    send(&[mouse(0, 0, MOUSEEVENTF_RIGHTUP)]);
}

/// The process whose window is at a point of the screen, and that window.
pub fn at(x: i32, y: i32) -> (u32, isize) {
    // SAFETY: reads window information.
    let h = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    (pid_of(h.0 as isize), h.0 as isize)
}

/// Brings a window to the front, as a click on it would.
pub fn to_front(h: isize) -> bool {
    for _ in 0..5 {
        send(&[mouse(0, 0, MOUSEEVENTF_MOVE)]);
        // SAFETY: valid window handle.
        unsafe {
            let _ = SetForegroundWindow(hwnd(h));
        }
        std::thread::sleep(Duration::from_millis(60));
        if front() == h {
            return true;
        }
    }
    false
}

// ---- pictures --------------------------------------------------------------------------------------

/// A part of the screen, four bytes for every point.
pub fn pixels(a: Area) -> windows::core::Result<Vec<u8>> {
    let (w, h) = (a.w.max(1), a.h.max(1));
    let mut px = vec![0u8; (w * h * 4) as usize];
    // SAFETY: GDI objects are made, used and freed here.
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(
            mem,
            0,
            0,
            w,
            h,
            Some(screen),
            a.x,
            a.y,
            SRCCOPY | CAPTUREBLT,
        );
        SelectObject(mem, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        ok?;
    }
    Ok(px)
}

/// How much two pictures of the same size differ, from 0 to 1.
pub fn difference(a: &[u8], b: &[u8]) -> f64 {
    let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
    let far = |x: &[u8; 4], y: &[u8; 4]| (0..3).any(|i| x[i].abs_diff(y[i]) > 24);
    let n = a.iter().zip(b).filter(|(x, y)| far(x, y)).count();
    n as f64 / a.len().max(1) as f64
}

/// Saves a part of the screen as a PNG file.
pub fn capture(a: Area, file: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let (w, h) = (a.w.max(1), a.h.max(1));
    let px = pixels(a)?;
    let rgb: Vec<u8> = px
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(file)?),
        w as u32,
        h as u32,
    );
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&rgb)?;
    Ok(())
}
