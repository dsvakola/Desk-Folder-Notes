//! Checks Desk & Folder Notes on a real PC: opens folder windows, makes notes, types, uses the
//! right-click menus, and measures how long everything takes. It works on its own test folders
//! and with its own copy of the program (another identifier), never with the user's notes.
//!
//!   dfn-check run  <name> <exe> <identifier> <root> <out> [short|hands]
//!   dfn-check menu <exe folder> <data folder> <root> <out>
//!   dfn-check outside <command> <file>
//!   dfn-check unmake <notes.json> <id>

mod events;
mod front;
mod load;
mod notice;
mod shell;
mod win;

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use win::Win;
use windows::Win32::Foundation::{CloseHandle, FILETIME, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetThreadPriority,
    THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenuItemCount, GetMenuItemRect, GetMenuState, GetMenuStringW, GetShellWindow, HMENU,
    MF_BYPOSITION, MF_HILITE, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
};
use windows::core::PWSTR;

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;
/// The entry of the test package. It is not called like the real one: the installed program may
/// have its entry in the same menu, and must not be used by this check.
const ENTRY: &str = "New Check Note";
/// How far below its top edge a desktop note can be dragged by its bar.
const BAR: f64 = 24.0;
const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789";

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn nap(n: u64) {
    std::thread::sleep(ms(n));
}

fn show(d: Option<Duration>) -> String {
    d.map_or_else(|| "never".into(), |d| format!("{} ms", d.as_millis()))
}

struct Report {
    name: String,
    out: PathBuf,
    file: fs::File,
    failed: Vec<String>,
}

impl Report {
    fn new(name: &str, out: &Path) -> Fallible<Self> {
        fs::create_dir_all(out)?;
        Ok(Self {
            name: name.into(),
            out: out.into(),
            file: fs::File::create(out.join(format!("{name}.txt")))?,
            failed: Vec::new(),
        })
    }
    fn say(&mut self, line: impl AsRef<str>) {
        println!("[{}] {}", self.name, line.as_ref());
        let _ = writeln!(self.file, "{}", line.as_ref());
        let _ = self.file.flush();
    }
    fn check(&mut self, what: &str, good: bool, more: &str) {
        self.say(format!(
            "{} {what}{}{more}",
            if good { "PASS" } else { "FAIL" },
            if more.is_empty() { "" } else { ": " }
        ));
        if !good {
            self.failed.push(what.into());
        }
    }
    fn picture(&mut self, area: win::Area, name: &str) {
        let file = self.out.join(format!("{}-{name}.png", self.name));
        if let Err(e) = win::capture(area, &file) {
            self.say(format!("   no picture {name}: {e}"));
        }
    }
    /// The PC is in use by somebody: wait until it is not.
    fn calm(&mut self) {
        if win::touched() {
            self.say("   (the mouse or keyboard was used by somebody else: waiting)");
            while win::idle() < 8.0 {
                nap(300);
            }
            win::mark_own();
        }
    }
}

/// The full name of a folder that exists (Windows may hand out the short form of TEMP).
fn long_name(p: &str) -> Fallible<PathBuf> {
    let full = fs::canonicalize(p)?;
    let text = full.to_string_lossy();
    Ok(PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)))
}

fn folder(root: &Path, name: &str) -> PathBuf {
    root.join("folders").join(name)
}

/// Test folders, and the notes and settings the test copy starts with.
fn prepare(root: &Path, data: &Path) -> Fallible<()> {
    for name in [
        "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
    ] {
        let f = folder(root, name);
        fs::create_dir_all(&f)?;
        for n in 1..=3 {
            fs::write(f.join(format!("{name} file {n}.txt")), "test")?;
        }
    }
    fs::create_dir_all(data)?;
    let settings = serde_json::json!({
        "contextMenuEnabled": false, "autostartEnabled": false, "firstRunDone": true,
        "backupEnabled": false, "backupPath": root.join("backup").to_string_lossy(),
    });
    fs::write(
        data.join("settings.json"),
        serde_json::to_vec_pretty(&settings)?,
    )?;
    let mut notes = Vec::new();
    let mut add = |id: &str, kind: &str, path: &Path, text: &str, colour: u8, x: i32| {
        let n = notes.len() as u64 + 1;
        notes.push(serde_json::json!({
            "id": id, "kind": kind, "path": path.to_string_lossy(),
            "html": text, "text": text, "colour": colour, "open": true,
            "x": x, "y": 260, "width": 300.0, "height": 240.0, "placed": kind == "desktop",
            "order": 0.0, "created": 1_760_000_000_000u64 + n, "updated": 1_760_000_000_000u64 + n,
            "deleted": 0,
        }));
    };
    let none = PathBuf::new();
    add(
        "c1",
        "desktop",
        &none,
        "First desktop note of the check",
        0,
        500,
    );
    add(
        "c2",
        "desktop",
        &none,
        "Second desktop note of the check",
        3,
        1150,
    );
    for (i, name) in ["One", "Two", "Three", "Four"].iter().enumerate() {
        let f = folder(root, name);
        // Every folder looks different: the notes of another one would be noticed.
        let items: Vec<String> = (0..4 + 6 * i)
            .map(|n| format!("{name} {}", n * (i + 3)))
            .collect();
        let text = format!("What folder {name} is for: {}", items.join(", "));
        add(&format!("f{i}a"), "folder", &f, &text, 1 + i as u8, 0);
        add(
            &format!("f{i}b"),
            "folder",
            &f,
            "And what to do next in it",
            2,
            0,
        );
    }
    let all = serde_json::json!({ "version": 1, "notes": notes });
    fs::write(data.join("notes.json"), serde_json::to_vec_pretty(&all)?)?;
    Ok(())
}

/// The texts saved for a folder (None: for the desktop).
fn saved(data: &Path, folder: Option<&Path>) -> Vec<String> {
    let Ok(text) = fs::read_to_string(data.join("notes.json")) else {
        return Vec::new();
    };
    let Ok(all) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let of = |n: &serde_json::Value| match folder {
        None => n["kind"] == "desktop",
        Some(f) => {
            n["kind"] == "folder"
                && n["path"]
                    .as_str()
                    .is_some_and(|p| p.eq_ignore_ascii_case(&f.to_string_lossy()))
        }
    };
    all["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| of(n) && n["deleted"] == 0)
        .map(|n| {
            n["text"]
                .as_str()
                .unwrap_or_default()
                .replace('\u{a0}', " ")
        })
        .collect()
}

/// Waits until a text has been saved.
fn wait_saved(data: &Path, folder: Option<&Path>, text: &str) -> Option<Duration> {
    win::wait(ms(6000), || {
        nap(20);
        saved(data, folder)
            .iter()
            .any(|t| t.contains(text))
            .then_some(())
    })
    .map(|(_, t)| t)
}

/// Does something, and meanwhile asks Explorer until it says that a window shows `place`: also
/// gives how long after `t0` that was.
fn asking<T>(place: &Path, t0: Instant, f: impl FnOnce() -> T) -> (T, Option<Duration>) {
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let asker = s.spawn(|| {
            // SAFETY: COM on this thread, for as long as it runs.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let shell = shell::Shell::new().ok()?;
            while !done.load(Ordering::Relaxed) {
                if shell.showing(place).is_some() {
                    return Some(t0.elapsed());
                }
                nap(10);
            }
            None
        });
        let v = f();
        done.store(true, Ordering::Relaxed);
        (v, asker.join().ok().flatten())
    })
}

fn cpu_ms(pid: u32) -> f64 {
    let (mut a, mut b, mut k, mut u) = <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
    // SAFETY: reads the times of a process.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return 0.0;
        };
        let _ = GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u);
        let _ = CloseHandle(p);
    }
    let v = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)) as f64;
    (v(k) + v(u)) / 10_000.0
}

fn image_of(pid: u32) -> String {
    let mut b = [0u16; 1024];
    let mut n = b.len() as u32;
    // SAFETY: reads the path of a process.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n);
        let _ = CloseHandle(p);
        if r.is_err() {
            return String::new();
        }
    }
    String::from_utf16_lossy(&b[..n as usize])
}

fn desktop_window() -> isize {
    // SAFETY: plain call.
    unsafe { GetShellWindow().0 as isize }
}

/// Middle value and largest value.
fn spread(mut v: Vec<u128>) -> String {
    if v.is_empty() {
        return "no values".into();
    }
    v.sort_unstable();
    format!(
        "middle {} ms, longest {} ms",
        v[v.len() / 2],
        v[v.len() - 1]
    )
}

/// The entries of an open menu: text and place on screen.
struct Popup {
    window: isize,
    handle: HMENU,
}

impl Popup {
    fn of(pid: u32) -> Option<Self> {
        const MN_GETHMENU: u32 = 0x01E1;
        let w = win::visible(Some(pid))
            .into_iter()
            .find(|w| w.class == "#32768")?;
        let mut h = 0usize;
        // SAFETY: a query with a time limit.
        unsafe {
            SendMessageTimeoutW(
                win::hwnd(w.h),
                MN_GETHMENU,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                2000,
                Some(&mut h),
            )
        };
        (h != 0).then_some(Self {
            window: w.h,
            handle: HMENU(h as *mut core::ffi::c_void),
        })
    }
    fn items(&self) -> Vec<(u32, String, win::Area)> {
        let mut out = Vec::new();
        // SAFETY: reads a menu.
        unsafe {
            for i in 0..GetMenuItemCount(Some(self.handle)).max(0) as u32 {
                let mut b = [0u16; 128];
                let n = GetMenuStringW(self.handle, i, Some(&mut b), MF_BYPOSITION);
                let mut r = RECT::default();
                if n > 0 && GetMenuItemRect(None, self.handle, i, &mut r).is_ok() {
                    let area = win::Area {
                        x: r.left,
                        y: r.top,
                        w: r.right - r.left,
                        h: r.bottom - r.top,
                    };
                    out.push((i, String::from_utf16_lossy(&b[..n as usize]), area));
                }
            }
        }
        out
    }
    fn lit(&self, i: u32) -> bool {
        // SAFETY: reads a menu.
        let s = unsafe { GetMenuState(self.handle, i, MF_BYPOSITION) };
        s != u32::MAX && s & MF_HILITE.0 != 0
    }
}

struct Check {
    r: Report,
    events: Option<events::Recorder>,
    exe: PathBuf,
    root: PathBuf,
    data: PathBuf,
    shell: shell::Shell,
    child: Option<Child>,
    pid: u32,
    scale: f64,
}

impl Check {
    fn px(&self, n: f64) -> i32 {
        (n * self.scale).round() as i32
    }

    /// Starts the program the way Windows does after signing in, and sees whether it keeps
    /// its hands off the keyboard.
    fn start(&mut self, what: &str) -> Fallible<()> {
        self.r.calm();
        win::to_front(desktop_window());
        let t0 = Instant::now();
        let child = Command::new(&self.exe).arg("--autostart").spawn()?;
        self.pid = child.id();
        self.child = Some(child);
        self.events = None;
        self.events = Some(events::Recorder::start(self.pid));
        let (mut notes, mut took, mut last) = (None, Vec::new(), 0);
        while t0.elapsed() < ms(7000) {
            if notes.is_none() && win::notes(self.pid).len() >= 2 {
                notes = Some(t0.elapsed());
            }
            let f = win::front();
            if f != last && win::pid_of(f) == self.pid {
                took.push(format!(
                    "{} at {} ms",
                    win::title_of(f),
                    t0.elapsed().as_millis()
                ));
            }
            last = f;
            nap(4);
        }
        self.r.say(format!(
            "{what}: desktop notes on screen after {}",
            show(notes)
        ));
        self.r.check(
            &format!("{what}: no note takes the keyboard by itself"),
            took.is_empty() && notes.is_some(),
            &took.join(", "),
        );
        Ok(())
    }

    fn quit(&mut self) {
        let _ = Command::new(&self.exe).arg("--quit").status();
        if let Some(mut c) = self.child.take() {
            let gone = win::wait(ms(10_000), || {
                nap(20);
                c.try_wait().ok().flatten()
            });
            match gone {
                Some((_, t)) => self
                    .r
                    .say(format!("left {} after being asked to", show(Some(t)))),
                None => {
                    self.r
                        .check("leaves when asked to", false, "had to be stopped");
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
        }
    }

    fn picture_of(&mut self, w: &Win, name: &str) {
        let a = win::area_of(w.h).grown(self.px(8.0));
        self.r.picture(a, name);
    }

    /// Opens a folder window; gives the times until the window was on screen, until Explorer said
    /// which folder it shows, and until its pane was on screen.
    fn open(&mut self, name: &str) -> Fallible<[Option<Duration>; 3]> {
        let is_folder = |w: &Win| w.class == "CabinetWClass";
        let before: HashSet<isize> = win::visible(None)
            .iter()
            .filter(|w| is_folder(w))
            .map(|w| w.h)
            .collect();
        let t0 = Instant::now();
        let place = folder(&self.root, name);
        Command::new("explorer.exe").arg(&place).spawn()?;
        let ((window, pane), told) = asking(&place, t0, || {
            let (mut window, mut pane) = (None, None);
            while t0.elapsed() < ms(12_000) {
                if window.is_none()
                    && win::visible(None)
                        .iter()
                        .any(|w| is_folder(w) && !before.contains(&w.h))
                {
                    window = Some(t0.elapsed());
                }
                if pane.is_none() && win::pane(self.pid).is_some() {
                    pane = Some(t0.elapsed());
                }
                if window.is_some() && pane.is_some() {
                    break;
                }
                nap(1);
            }
            (window, pane)
        });
        Ok([window, told, pane])
    }

    /// The pane has just appeared: after how many ms does it look the way it stays?
    fn drawn(&self) -> Option<u128> {
        let area = win::pane(self.pid)?.area;
        let t0 = Instant::now();
        let mut seen = Vec::new();
        while t0.elapsed() < ms(600) {
            let at = t0.elapsed().as_millis();
            seen.push((at, win::pixels(area).ok()?));
            nap(4);
        }
        let last = &seen.last()?.1;
        let wrong = seen
            .iter()
            .rposition(|(_, p)| win::difference(p, last) > 0.01);
        Some(wrong.map_or(0, |i| seen[i + 1].0))
    }

    /// Opens a folder without notes and brings its window to the front.
    fn open_plain(&mut self, name: &str) -> Fallible<Option<shell::Folder>> {
        let f = folder(&self.root, name);
        Command::new("explorer.exe").arg(&f).spawn()?;
        let shown = win::wait(ms(10_000), || {
            nap(60);
            self.shell.showing(&f).filter(|w| win::on_screen(w.h))
        });
        nap(900);
        if let Some((w, _)) = &shown {
            win::to_front(w.h);
        }
        Ok(shown.map(|(w, _)| w))
    }

    fn close(&mut self) -> Option<Duration> {
        self.shell.close_tests();
        let gone = win::wait(ms(5000), || win::pane(self.pid).is_none().then_some(()));
        nap(500);
        gone.map(|(_, t)| t)
    }

    /// Folder after folder is opened: how long after the window does its note appear?
    fn open_many(&mut self, what: &str, times: usize, picture: bool) -> Fallible<()> {
        let names = ["One", "Two", "Three", "Four"];
        let (mut late, mut all, mut hidden) = (Vec::new(), true, Vec::new());
        let (mut ours, mut drawn) = (Vec::new(), Vec::new());
        for i in 0..times {
            self.r.calm();
            let [w, t, p] = self.open(names[i % names.len()])?;
            let d = self.drawn();
            self.r.say(format!(
                "   {what}, folder {}: window after {}, Explorer names the folder after {}, note after {}, looks as it stays {} later",
                names[i % names.len()],
                show(w),
                show(t),
                show(p),
                d.map_or_else(|| "?".into(), |d| format!("{d} ms"))
            ));
            drawn.extend(d);
            if let (Some(t), Some(p)) = (t, p) {
                ours.push(p.saturating_sub(t).as_millis());
            }
            match (w, p) {
                (Some(w), Some(p)) => late.push(p.saturating_sub(w).as_millis()),
                (None, Some(_)) => {}
                _ => all = false,
            }
            if picture
                && i == 0
                && let Some(p) = win::pane(self.pid)
            {
                self.picture_of(&p, "pane");
                if let Some(f) = self.shell.showing(&folder(&self.root, names[0])) {
                    let a = win::area_of(f.h).with(p.area);
                    self.r.picture(a, "folder-and-pane");
                }
            }
            match self.close() {
                Some(t) => hidden.push(t.as_millis()),
                None => all = false,
            }
        }
        self.r.check(
            &format!("{what}: every folder showed its notes, and hid them when it closed"),
            all,
            "",
        );
        self.r.say(format!(
            "RESULT {what}, note after its window: {}",
            spread(late)
        ));
        self.r.say(format!(
            "RESULT {what}, note after Explorer names the folder: {}",
            spread(ours)
        ));
        self.r.say(format!(
            "RESULT {what}, note looks as it stays, after it appears: {}",
            spread(drawn)
        ));
        self.r.say(format!(
            "RESULT {what}, note gone after closing: {}",
            spread(hidden)
        ));
        Ok(())
    }

    /// Going from folder to folder inside one window.
    fn wander(&mut self, what: &str, rounds: usize) -> Fallible<()> {
        self.r.calm();
        let Some(f) = self.open_plain("Five")? else {
            self.r
                .check(&format!("{what}: a folder window opens"), false, "");
            return Ok(());
        };
        let (mut on, mut off, mut all) = (Vec::new(), Vec::new(), true);
        let mut drawn = Vec::new();
        let pid = self.pid;
        for i in 0..rounds {
            self.r.calm();
            let mut line = format!("   {what}, round {}:", i + 1);
            for (there, place) in [(true, ["One", "Two", "Three"][i % 3]), (false, "Six")] {
                let to = folder(&self.root, place);
                let t0 = Instant::now();
                self.shell.go(&f, &to)?;
                let went = t0.elapsed();
                let (seen, told) = asking(&to, t0, || {
                    win::wait(ms(8000), || {
                        (win::pane(pid).is_some() == there).then(|| t0.elapsed())
                    })
                });
                let at = seen.map(|(t, _)| t);
                if there {
                    drawn.extend(self.drawn());
                }
                line.push_str(&format!(
                    " {place}: asked in {}, Explorer names it after {}, note {} after {};",
                    show(Some(went)),
                    show(told),
                    if there { "there" } else { "gone" },
                    show(at)
                ));
                match at {
                    Some(t) if there => on.push(t.as_millis()),
                    Some(t) => off.push(t.as_millis()),
                    None => all = false,
                }
                nap(600);
            }
            self.r.say(line);
        }
        self.close();
        self.r.check(
            &format!("{what}: notes come and go with the folder"),
            all,
            "",
        );
        self.r
            .say(format!("RESULT {what}, note on screen: {}", spread(on)));
        self.r.say(format!(
            "RESULT {what}, note looks as it stays, after it appears: {}",
            spread(drawn)
        ));
        self.r
            .say(format!("RESULT {what}, note gone again: {}", spread(off)));
        Ok(())
    }

    /// "New Desk & Folder Note" in a folder: the cursor must be in the note by itself.
    fn new_in_folder(&mut self, what: &str, name: &str, text: &str, every: u64) -> Fallible<()> {
        self.r.calm();
        let f = folder(&self.root, name);
        let Some(w) = self.open_plain(name)? else {
            self.r
                .check(&format!("{what}: a folder window opens"), false, "");
            return Ok(());
        };
        if win::front() != w.h {
            self.r.say("   the folder window did not come to the front");
        }
        let t0 = Instant::now();
        self.shell
            .start(&self.exe, &format!("--new-note \"{}\"", f.display()))?;
        let on = win::wait(ms(8000), || win::pane(self.pid));
        let ready = win::wait(ms(6000), || win::front_is(self.pid).then_some(()));
        let at = ready.map(|_| t0.elapsed());
        self.r.say(format!(
            "RESULT {what}: note on screen after {}, ready to type after {}",
            show(on.as_ref().map(|(_, t)| *t)),
            show(at)
        ));
        self.type_and_check(what, Some(&f), text, every);
        if let Some(p) = win::pane(self.pid) {
            self.picture_of(&p, &format!("new-in-{name}"));
        }
        Ok(())
    }

    /// Types while the note has the keyboard, watches how quickly its window answers, and
    /// compares what was saved.
    fn type_and_check(&mut self, what: &str, f: Option<&Path>, text: &str, every: u64) {
        // The program itself may have made an empty mouse event to get to the front.
        win::mark_own();
        let front = win::front();
        let stop = AtomicBool::new(false);
        let (typed, answers) = std::thread::scope(|s| {
            let asker = s.spawn(|| {
                let mut v = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    v.push(win::answer_time(front).map_or(5000, |t| t.as_millis()));
                    nap(40);
                }
                v
            });
            let typed = win::type_text(self.pid, text, ms(every));
            stop.store(true, Ordering::Relaxed);
            (typed, asker.join().unwrap_or_default())
        });
        let whole = typed == text.len();
        let done = wait_saved(&self.data, f, text);
        let more = if done.is_some() {
            format!("saved {} after the last key", show(done))
        } else {
            format!(
                "typed {typed} of {}, saved {:?}",
                text.len(),
                saved(&self.data, f)
            )
        };
        self.r.check(
            &format!("{what}: what is typed at once arrives completely"),
            whole && done.is_some(),
            &more,
        );
        self.r.say(format!(
            "RESULT {what}, answers while typing: {}",
            spread(answers)
        ));
    }

    /// What Windows did around a moment, for the report.
    fn tell_events(&mut self, at: Instant) {
        for line in events::around(at, ms(3000)).iter().take(150) {
            self.r.say(line);
        }
    }

    /// New notes, typed into as soon as their page has the keyboard: no letter may be lost.
    fn first_letters(&mut self) -> Fallible<()> {
        for name in ["Five", "Six", "Seven", "Eight"] {
            self.r.calm();
            if self.open_plain(name)?.is_none() {
                self.r.check("a folder window opens", false, name);
                continue;
            }
            let f = folder(&self.root, name);
            self.first_letter(&format!("new note in {name}"), Some(&f))?;
            self.close();
        }
        for n in 1..=4 {
            self.r.calm();
            win::to_front(desktop_window());
            nap(300);
            self.first_letter(&format!("new desktop note {n}"), None)?;
        }
        Ok(())
    }

    fn first_letter(&mut self, what: &str, f: Option<&Path>) -> Fallible<()> {
        events::forget();
        let place = f.map_or("--desktop".into(), |f| format!("\"{}\"", f.display()));
        self.shell
            .start(&self.exe, &format!("--new-note {place}"))?;
        let front = win::wait(ms(8000), || win::front_is(self.pid).then_some(()));
        let page = win::wait(ms(3000), || win::page_ready(self.pid).then_some(()));
        let at = Instant::now();
        events::note("--- typing starts".into());
        win::mark_own();
        let text = format!("{what} {LETTERS}");
        let typed = win::type_text(self.pid, &text, ms(15));
        events::note("--- all is typed".into());
        let done = wait_saved(&self.data, f, &text);
        let good = typed == text.len() && done.is_some();
        self.r.check(
            &format!("{what}: what is typed at once arrives completely"),
            good,
            &format!(
                "in front after {}, its page has the keyboard {} later{}",
                show(front.map(|x| x.1)),
                show(page.map(|x| x.1)),
                if good {
                    String::new()
                } else {
                    format!(
                        ", typed {typed} of {}, saved {:?}",
                        text.len(),
                        saved(&self.data, f)
                    )
                }
            ),
        );
        if !good {
            self.tell_events(at);
        }
        Ok(())
    }

    /// Right-clicks at all moments: the menu must open every time, light up under the mouse, and
    /// go when somebody clicks beside it.
    fn right_clicks(&mut self) -> Fallible<()> {
        let names = ["One", "Two", "Three", "Four"];
        self.open(names[0])?;
        for (n, pause) in [1200, 300, 150, 600, 80, 2500, 400, 900].iter().enumerate() {
            nap(*pause);
            if let Some(p) = win::pane(self.pid) {
                self.one_right_click(&format!("right-click {} in a note", n + 1), &p);
            }
        }
        // One window after another: some of these come just when the program builds the pane
        // that it keeps ready for the next one.
        for (n, after) in [2300, 2450, 2600, 2750, 2900, 3100].iter().enumerate() {
            let before: HashSet<isize> = win::panes(self.pid).iter().map(|w| w.h).collect();
            Command::new("explorer.exe")
                .arg(folder(&self.root, names[(n + 1) % names.len()]))
                .spawn()?;
            let new = win::wait(ms(8000), || {
                win::panes(self.pid)
                    .into_iter()
                    .find(|w| !before.contains(&w.h))
            });
            let Some((p, _)) = new else {
                self.r.check("one more window gets its note", false, "");
                continue;
            };
            nap(*after);
            let what = format!("right-click {after} ms after the note came");
            self.one_right_click(&what, &p);
            nap(700);
        }
        self.close();
        win::to_front(desktop_window());
        nap(500);
        for (n, w) in win::notes(self.pid).iter().take(4).enumerate() {
            self.one_right_click(&format!("right-click in desktop note {}", n + 1), w);
            nap(300);
        }
        Ok(())
    }

    fn one_right_click(&mut self, what: &str, w: &Win) {
        self.r.calm();
        let a = win::area_of(w.h);
        let down = if w.title == win::PANE {
            self.px(26.0)
        } else {
            self.px(70.0)
        };
        let (x, y) = (a.x + a.w / 2, a.y + down.min(a.h / 2));
        win::move_to(x, y);
        nap(60);
        if win::at(x, y).1 != w.h {
            self.r
                .say(format!("   {what}: covered by something, left out"));
            return;
        }
        events::forget();
        let t0 = Instant::now();
        win::right_click();
        let Some((menu, t)) = win::wait(ms(3000), || Popup::of(self.pid)) else {
            self.r.check(&format!("{what}: the menu opens"), false, "");
            self.r.say(format!(
                "   the note's window answers within {}",
                show(win::answer_time(w.h))
            ));
            self.tell_events(t0);
            self.r.picture(a.grown(300), "no-menu");
            let t1 = Instant::now();
            win::right_click();
            let again = win::wait(ms(3000), || Popup::of(self.pid));
            self.r.say(format!(
                "   the next right-click: menu after {}",
                show(again.map(|m| m.1))
            ));
            self.tell_events(t1);
            win::key(VK_ESCAPE);
            nap(500);
            return;
        };
        nap(120);
        let lit = menu.items().first().and_then(|(i, _, e)| {
            win::move_to(e.x + e.w / 2, e.y + e.h / 2);
            win::wait(ms(1500), || menu.lit(*i).then_some(()))
        });
        // A click on the note, beside the menu.
        let m = win::area_of(menu.window);
        let beside = [a.x + 24, a.x + a.w - 24]
            .into_iter()
            .find(|x| *x < m.x || *x > m.x + m.w);
        if let Some(x) = beside {
            win::move_to(x, y);
            nap(40);
            win::left_click();
        } else {
            win::key(VK_ESCAPE);
        }
        let gone = win::wait(ms(3000), || Popup::of(self.pid).is_none().then_some(()));
        let good = lit.is_some() && gone.is_some();
        self.r.check(
            what,
            good,
            &format!(
                "menu after {}, lights up after {}, gone after {}",
                show(Some(t)),
                show(lit.map(|l| l.1)),
                show(gone.map(|g| g.1))
            ),
        );
        if !good {
            self.tell_events(t0);
        }
    }

    /// The right-click menu of a note in the pane: every entry must light up under the mouse,
    /// and "New note below" must work.
    fn pane_menu(&mut self, what: &str, name: &str) {
        self.r.calm();
        let Some(p) = win::pane(self.pid) else {
            self.r.check(&format!("{what}: a pane is there"), false, "");
            return;
        };
        let (x, y) = (
            p.area.x + p.area.w / 2,
            p.area.y + self.px(26.0).min(p.area.h / 2),
        );
        win::move_to(x, y);
        nap(60);
        if win::at(x, y).0 != self.pid {
            self.r
                .check(&format!("{what}: the mouse reaches the note"), false, "");
            return;
        }
        events::forget();
        let t0 = Instant::now();
        win::right_click();
        let Some((menu, t)) = win::wait(ms(8000), || Popup::of(self.pid)) else {
            self.r.check(&format!("{what}: the menu opens"), false, "");
            self.tell_events(t0);
            return;
        };
        self.r
            .say(format!("RESULT {what}: menu open after {}", show(Some(t))));
        nap(200);
        let items = menu.items();
        let (mut lit, mut slow) = (0, Vec::new());
        for (i, _, a) in &items {
            win::move_to(a.x + a.w / 2, a.y + a.h / 2);
            if let Some((_, t)) = win::wait(ms(1500), || menu.lit(*i).then_some(())) {
                lit += 1;
                slow.push(t.as_millis());
            }
        }
        self.r
            .picture(win::area_of(menu.window).grown(4), &format!("menu-{name}"));
        self.r.check(
            &format!("{what}: menu entries light up under the mouse"),
            lit == items.len() && lit > 0,
            &format!("{lit} of {}, {}", items.len(), spread(slow)),
        );
        let f = folder(&self.root, name);
        let before = saved(&self.data, Some(&f)).len();
        match items
            .iter()
            .find(|(_, t, _)| t.starts_with("New note below"))
        {
            Some((_, _, a)) => {
                win::move_to(a.x + a.w / 2, a.y + a.h / 2);
                nap(80);
                win::left_click();
                let more = win::wait(ms(5000), || {
                    nap(20);
                    (saved(&self.data, Some(&f)).len() > before).then_some(())
                });
                self.r.say(format!(
                    "   {what}: new strip saved after {}",
                    show(more.map(|m| m.1))
                ));
                nap(150);
                let text = format!("below in {name} {LETTERS}");
                self.type_and_check(&format!("{what}, New note below"), Some(&f), &text, 20);
            }
            None => {
                self.r
                    .check(&format!("{what}: menu has New note below"), false, "");
                win::key(VK_ESCAPE);
            }
        }
    }

    /// A new note on the desktop, a note clicked, left and dragged.
    fn on_desktop(&mut self) -> Fallible<()> {
        self.r.calm();
        win::to_front(desktop_window());
        nap(200);
        let before: HashSet<isize> = win::notes(self.pid).iter().map(|w| w.h).collect();
        let t0 = Instant::now();
        self.shell.start(&self.exe, "--new-note --desktop")?;
        let new = win::wait(ms(8000), || {
            win::notes(self.pid)
                .into_iter()
                .find(|w| !before.contains(&w.h))
        });
        let ready = win::wait(ms(6000), || win::front_is(self.pid).then_some(()));
        self.r.say(format!(
            "RESULT new desktop note: on screen after {}, ready to type after {}",
            show(new.as_ref().map(|(_, t)| *t)),
            show(ready.map(|_| t0.elapsed()))
        ));
        let text = format!("desktop {LETTERS}");
        self.type_and_check("new desktop note", None, &text, 15);
        if let Some((w, _)) = &new {
            self.picture_of(w, "new-desktop-note");
        }
        win::to_front(desktop_window());
        nap(700);
        if let Some((w, _)) = &new {
            self.picture_of(w, "desktop-note-left");
        }

        let olds: Vec<Win> = win::notes(self.pid)
            .into_iter()
            .filter(|w| before.contains(&w.h))
            .collect();
        for (n, w) in olds.iter().enumerate() {
            self.picture_of(w, &format!("desktop-note-{n}-at-rest"));
        }
        // One that nothing covers.
        let free = olds.iter().find(|w| {
            let (x, y) = (w.area.x + w.area.w / 2, w.area.y + w.area.h / 2);
            win::at(x, y).1 == w.h && win::at(x, w.area.y + self.px(BAR)).1 == w.h
        });
        let Some(w) = free.cloned() else {
            self.r
                .say("   both older desktop notes are covered: not clicked");
            return Ok(());
        };
        self.r.calm();
        win::move_to(w.area.x + w.area.w / 2, w.area.y + w.area.h / 2);
        nap(60);
        win::left_click();
        let took = win::wait(ms(3000), || (win::front() == w.h).then_some(()));
        self.r.check(
            "a click into a desktop note gives it the keyboard",
            took.is_some(),
            "",
        );
        nap(400);
        self.picture_of(&w, "desktop-note-clicked");
        self.type_and_check("clicked desktop note", None, "typed after a click", 20);
        win::to_front(desktop_window());
        nap(700);
        self.picture_of(&w, "desktop-note-after-use");

        // Dragged by its bar.
        let (x, y) = (w.area.x + w.area.w / 2, w.area.y + self.px(BAR));
        win::move_to(x, y);
        nap(60);
        win::left(true);
        for i in 1..=12 {
            nap(16);
            win::move_to(x + i * self.px(5.0), y + i * self.px(3.0));
        }
        nap(60);
        win::left(false);
        nap(500);
        let now = win::area_of(w.h);
        self.r.check(
            "a desktop note moves when its bar is dragged",
            (now.x - w.area.x - self.px(60.0)).abs() <= self.px(6.0)
                && (now.y - w.area.y - self.px(36.0)).abs() <= self.px(6.0),
            &format!("moved by {}, {}", now.x - w.area.x, now.y - w.area.y),
        );
        self.picture_of(&w, "desktop-note-dragged");
        win::to_front(desktop_window());
        nap(400);
        Ok(())
    }

    /// The program in front has stopped responding, and stays so for a while.
    fn beside_a_stuck_program(&mut self) -> Fallible<()> {
        let what = "stuck program in front, new note";
        self.r.calm();
        let f = folder(&self.root, "Eight");
        if self.open_plain("Eight")?.is_none() {
            return Err("the folder window did not open".into());
        }
        let stuck = front::Stuck::open(120, 160);
        win::to_front(stuck.window());
        nap(300);
        stuck.block();
        nap(300);
        self.shell
            .start(&self.exe, &format!("--new-note \"{}\"", f.display()))?;
        let on = win::wait(ms(8000), || win::pane(self.pid));
        let ready = win::wait(ms(4000), || win::front_is(self.pid).then_some(()));
        self.r.say(format!(
            "RESULT {what}: on screen after {}, has the keyboard after {} more",
            show(on.map(|(_, t)| t)),
            show(ready.as_ref().map(|(_, t)| *t))
        ));
        if ready.is_none()
            && let Some(p) = win::pane(self.pid)
        {
            // It may stay behind the other program; then the user clicks it.
            win::move_to(
                p.area.x + p.area.w / 2,
                p.area.y + self.px(26.0).min(p.area.h / 2),
            );
            nap(60);
            win::left_click();
            let t = win::wait(ms(4000), || win::front_is(self.pid).then_some(()));
            self.r.say(format!(
                "   after a click: has the keyboard after {}",
                show(t.map(|(_, t)| t))
            ));
        }
        let text = format!("beside a stuck program {LETTERS}");
        self.type_and_check(what, Some(&f), &text, 30);
        self.pane_menu("stuck program in front, right-click", "Eight");
        drop(stuck);
        nap(300);
        self.close();
        Ok(())
    }

    fn at_rest(&mut self) -> Fallible<()> {
        self.open("One")?;
        nap(8000);
        let used = |pid| {
            let (a, t0) = (cpu_ms(pid), Instant::now());
            nap(5000);
            (cpu_ms(pid) - a) / t0.elapsed().as_secs_f64()
        };
        let rest = used(self.pid);
        let churn = load::Churn::start(&folder(&self.root, "One"));
        nap(1000);
        let busy = used(self.pid);
        drop(churn);
        self.r.say(format!(
            "RESULT with a folder open: {rest:.1} ms processor time a second, and {busy:.1} while files come and go in it"
        ));
        self.close();
        Ok(())
    }

    /// One part of the check; when it cannot be made, the next ones still are.
    fn part(&mut self, what: &str, f: impl FnOnce(&mut Self) -> Fallible<()>) {
        if let Err(e) = f(self) {
            self.r
                .check(&format!("{what}: could be checked"), false, &e.to_string());
            self.close();
        }
    }

    /// Only typing and right-clicking, at all moments.
    fn hands(&mut self) {
        self.part("start 1", |c| c.start("start 1"));
        self.part("first letters", Self::first_letters);
        self.part("right-clicks", Self::right_clicks);
    }

    fn all(&mut self, short: bool) {
        self.part("start 1", |c| c.start("start 1"));
        for (n, w) in win::notes(self.pid).iter().enumerate() {
            self.picture_of(w, &format!("start-note-{n}"));
        }
        self.r
            .say(format!("windows of the program: {}", win::count(self.pid)));
        let (many, few) = if short { (4, 3) } else { (8, 5) };
        self.part("open", |c| c.open_many("open", many, true));
        self.part("go to a folder", |c| c.wander("go to a folder", few));
        let first = format!("first note {LETTERS}");
        self.part("new note", |c| {
            c.new_in_folder("new note in a folder without notes", "Five", &first, 15)?;
            c.pane_menu("right-click in the pane", "Five");
            c.close();
            Ok(())
        });
        let more = format!("one more {LETTERS}");
        self.part("second new note", |c| {
            c.new_in_folder("new note in a folder with notes", "One", &more, 15)?;
            c.close();
            Ok(())
        });
        self.part("desktop notes", Self::on_desktop);
        self.part("at rest", Self::at_rest);

        // The same while the computer is as busy as during a build.
        let load = load::Load::start(&self.root);
        nap(1500);
        self.part("busy, open", |c| c.open_many("busy, open", 4, false));
        self.part("busy, go to a folder", |c| {
            c.wander("busy, go to a folder", 3)
        });
        let long = format!("written while the computer is busy {LETTERS} {LETTERS} {LETTERS}");
        self.part("busy, new note", |c| {
            c.new_in_folder("busy, new note", "Six", &long, 30)?;
            c.pane_menu("busy, right-click", "Six");
            c.close();
            Ok(())
        });
        // A folder that a build is working in, open in Explorer.
        let long = format!("written in a folder where files come and go {LETTERS} {LETTERS}");
        self.part("folder of a build", |c| {
            let _churn = load::Churn::start(&folder(&c.root, "Seven"));
            c.new_in_folder("folder of a build, new note", "Seven", &long, 30)?;
            c.pane_menu("folder of a build, right-click", "Seven");
            c.close();
            Ok(())
        });
        drop(load);
        nap(1500);
        self.part("a stuck program in front", Self::beside_a_stuck_program);

        if !short {
            for n in 2..=3 {
                self.quit();
                self.part(&format!("start {n}"), |c| c.start(&format!("start {n}")));
            }
        }
    }
}

fn wait_for_quiet(r: &mut Report) -> Fallible<()> {
    let t0 = Instant::now();
    while win::idle() < 12.0 || win::locked() {
        if t0.elapsed() > Duration::from_secs(600) {
            let why = if win::locked() { "locked" } else { "in use" };
            return Err(format!("the PC was {why} for 10 minutes: nothing was checked").into());
        }
        nap(500);
    }
    r.say(format!(
        "the PC was free after {} s",
        t0.elapsed().as_secs()
    ));
    Ok(())
}

fn run(a: &[String]) -> Fallible<bool> {
    let [name, exe, id, root, out] = a.get(..5).ok_or("too few arguments")? else {
        return Err("too few arguments".into());
    };
    let mode = a.get(5).map_or("", String::as_str);
    let (exe, root) = (PathBuf::from(exe), long_name(root)?);
    if !id.ends_with(".check-new") && !id.ends_with(".check-old") {
        return Err("only a test identifier may be used".into());
    }
    let data = PathBuf::from(std::env::var("APPDATA")?).join(id);
    prepare(&root, &data)?;
    let mut r = Report::new(name, Path::new(out))?;
    // SAFETY: plain call.
    let dpi = unsafe { GetDpiForSystem() };
    r.say(format!(
        "{} on {} processors, scaling {} %",
        exe.display(),
        std::thread::available_parallelism()?,
        dpi * 100 / 96
    ));
    wait_for_quiet(&mut r)?;
    let shell = shell::Shell::new()?;
    let minutes = match mode {
        "hands" => 2,
        "short" => 3,
        _ => 5,
    };
    let _notice = notice::Notice::show(&format!(
        "Desk & Folder Notes is being tested on this PC. Please leave the mouse and the keyboard alone for about {minutes} minutes. This message goes away when it is finished.",
    ));
    nap(4000);
    let before = win::front();
    win::mark_own();
    shell.clear_desktop(true)?;
    nap(900);
    let mut c = Check {
        r,
        events: None,
        exe,
        root,
        data,
        shell,
        child: None,
        pid: 0,
        scale: f64::from(dpi) / 96.0,
    };
    if mode == "hands" {
        c.hands();
    } else {
        c.all(mode == "short");
    }
    c.shell.close_tests();
    c.quit();
    let _ = c.shell.clear_desktop(false);
    nap(500);
    win::to_front(before);
    let failed = c.r.failed.clone();
    c.r.say(if failed.is_empty() {
        "ALL PASSED".to_string()
    } else {
        format!("FAILED {}: {}", failed.len(), failed.join(" | "))
    });
    Ok(failed.is_empty())
}

/// The entry in Explorer's right-click menu, as the installed Store package puts it there.
fn menu(a: &[String]) -> Fallible<bool> {
    let [stage, data, root, out] = a.get(..4).ok_or("too few arguments")? else {
        return Err("too few arguments".into());
    };
    let (root, data) = (long_name(root)?, PathBuf::from(data));
    let stage = &long_name(stage)?.to_string_lossy().into_owned();
    for name in ["Seven", "Eight"] {
        fs::create_dir_all(folder(&root, name))?;
        fs::write(folder(&root, name).join("file.txt"), "test")?;
    }
    let mut r = Report::new("menu", Path::new(out))?;
    for (what, place) in [
        ("folder", Some(folder(&root, "Seven"))),
        ("drive", Some(PathBuf::from("C:\\"))),
        ("desktop", None),
    ] {
        let has = |list: &[String]| list.iter().any(|t| t.contains(ENTRY));
        let mut list = shell::background_menu(place.as_deref());
        for _ in 0..5 {
            if list.as_ref().is_ok_and(|l| has(l)) {
                break;
            }
            // Windows fetches the entries of packages in the background.
            nap(400);
            list = shell::background_menu(place.as_deref());
        }
        match list {
            Ok(list) => {
                let there = has(&list);
                r.check(
                    &format!("the shell's menu of a {what} has the entry"),
                    there,
                    &list.join(" | "),
                );
            }
            Err(e) => r.check(
                &format!("the shell's menu of a {what}"),
                false,
                &e.to_string(),
            ),
        }
    }
    wait_for_quiet(&mut r)?;
    let shell = shell::Shell::new()?;
    let _notice = notice::Notice::show(
        "Desk & Folder Notes is being tested on this PC. Please leave the mouse and the keyboard alone for one minute. This message goes away when it is finished.",
    );
    nap(4000);
    let before = win::front();
    win::mark_own();
    shell.clear_desktop(true)?;
    nap(900);
    let done = menu_clicks(&mut r, &shell, stage, &data, &root);
    shell.close_tests();
    let _ = shell.clear_desktop(false);
    nap(500);
    win::to_front(before);
    if let Err(e) = done {
        r.check("all checks could be made", false, &e.to_string());
    }
    let failed = r.failed.clone();
    r.say(if failed.is_empty() {
        "ALL PASSED".to_string()
    } else {
        format!("FAILED {}: {}", failed.len(), failed.join(" | "))
    });
    Ok(failed.is_empty())
}

fn menu_clicks(
    r: &mut Report,
    shell: &shell::Shell,
    stage: &str,
    data: &Path,
    root: &Path,
) -> Fallible<()> {
    // In a folder window.
    let f = folder(root, "Seven");
    Command::new("explorer.exe").arg(&f).spawn()?;
    let Some((w, _)) = win::wait(ms(10_000), || {
        nap(60);
        shell.showing(&f).filter(|w| win::on_screen(w.h))
    }) else {
        return Err("the folder window did not open".into());
    };
    nap(1200);
    win::to_front(w.h);
    let v = shell.view_area(&w).ok_or("the file list was not found")?;
    choose(
        r,
        "folder",
        (v.x + v.w / 2, v.y + v.h * 3 / 4),
        stage,
        data,
        Some(&f),
    )?;
    shell.close_tests();
    nap(800);
    // On the desktop.
    win::to_front(desktop_window());
    let d = win::area_of(desktop_window());
    let spots = [
        (0.62, 0.55),
        (0.75, 0.7),
        (0.5, 0.75),
        (0.4, 0.4),
        (0.85, 0.35),
    ];
    let Some(p) = spots
        .iter()
        .map(|(x, y)| {
            (
                d.x + (f64::from(d.w) * x) as i32,
                d.y + (f64::from(d.h) * y) as i32,
            )
        })
        .find(|p| {
            shell::empty_place(*p)
                && win::pid_of(win::at(p.0, p.1).1) == win::pid_of(desktop_window())
        })
    else {
        return Err("no empty place was found on the desktop".into());
    };
    choose(r, "desktop", p, stage, data, None)
}

/// Right-clicks, takes a picture of the menu, chooses the entry and types into the note.
fn choose(
    r: &mut Report,
    what: &str,
    at: (i32, i32),
    stage: &str,
    data: &Path,
    f: Option<&Path>,
) -> Fallible<()> {
    r.calm();
    let before: HashSet<isize> = win::visible(None).iter().map(|w| w.h).collect();
    win::move_to(at.0, at.1);
    nap(100);
    let t0 = Instant::now();
    win::right_click();
    let found = win::wait(ms(6000), || {
        nap(30);
        let new: Vec<isize> = win::visible(None)
            .iter()
            .filter(|w| !before.contains(&w.h))
            .map(|w| w.h)
            .collect();
        shell::find_named(&new, ENTRY)
    });
    nap(500);
    for (i, w) in win::visible(None)
        .iter()
        .filter(|w| !before.contains(&w.h))
        .enumerate()
    {
        r.say(format!(
            "   new window {} {:?} {:?}",
            w.class, w.title, w.area
        ));
        r.picture(w.area, &format!("{what}-{i}"));
    }
    r.check(
        &format!("the right-click menu of a {what} shows the entry"),
        found.is_some(),
        &format!("after {}", show(found.as_ref().map(|_| t0.elapsed()))),
    );
    let Some((a, _)) = found else {
        win::key(VK_ESCAPE);
        nap(300);
        return Ok(());
    };
    win::move_to(a.x + a.w / 2, a.y + a.h / 2);
    nap(150);
    let t0 = Instant::now();
    win::left_click();
    let title = if f.is_some() { win::PANE } else { win::NOTE };
    let ready = win::wait(ms(20_000), || {
        let h = win::front();
        (win::title_of(h) == title
            && image_of(win::pid_of(h))
                .to_lowercase()
                .starts_with(&stage.to_lowercase()))
        .then(|| win::pid_of(h))
    });
    r.say(format!(
        "RESULT {what}: ready to type {} after the click",
        show(ready.as_ref().map(|_| t0.elapsed()))
    ));
    let text = format!("{what} {LETTERS}");
    let typed = ready.map_or(0, |(pid, _)| win::type_text(pid, &text, ms(15)));
    let done = wait_saved(data, f, &text);
    r.check(
        &format!("{what}: chosen from the menu, typed at once, saved completely"),
        typed == text.len() && done.is_some(),
        &format!(
            "typed {typed} of {}, saved {:?}",
            text.len(),
            saved(data, f)
        ),
    );
    if let Some((pid, _)) = ready
        && let Some(w) = win::visible(Some(pid))
            .into_iter()
            .find(|w| w.title == title)
    {
        r.picture(w.area.grown(8), &format!("{what}-note"));
    }
    Ok(())
}

/// Removes a note that this check once made by mistake among the user's own notes: an empty
/// desktop note, through its own bin button. Nothing is done unless everything fits: the note is
/// still empty, and exactly one window of the program is where the note is.
fn unmake(a: &[String]) -> Fallible<bool> {
    let [file, id] = a.get(..2).ok_or("too few arguments")? else {
        return Err("too few arguments".into());
    };
    let note = || -> Option<serde_json::Value> {
        let all: serde_json::Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        let list = all["notes"].as_array()?;
        list.iter().find(|n| n["id"] == id.as_str()).cloned()
    };
    let empty = |n: &serde_json::Value| {
        let nothing = |key: &str| n[key].as_str().is_some_and(|t| t.trim().is_empty());
        n["kind"] == "desktop" && n["deleted"] == 0 && n["open"] == true && nothing("text")
    };
    let n = note().ok_or("there is no such note")?;
    if !empty(&n) {
        return Err("the note is not open, not empty or deleted already: left alone".into());
    }
    let at = (n["x"].as_i64(), n["y"].as_i64());
    let fits: Vec<Win> = win::visible(None)
        .into_iter()
        .filter(|w| w.title == win::NOTE)
        .filter(|w| (Some(w.area.x.into()), Some(w.area.y.into())) == at)
        .filter(|w| {
            image_of(win::pid_of(w.h))
                .to_lowercase()
                .ends_with(r"\desk and folder notes\deskfoldernotes.exe")
        })
        .collect();
    let [w] = fits.as_slice() else {
        return Err(format!("{} windows are where the note is: left alone", fits.len()).into());
    };
    while win::idle() < 5.0 || win::locked() {
        nap(300);
    }
    let before = win::front();
    // Its buttons are there only while the note has the keyboard.
    win::to_front(w.h);
    let pressed = |name: &str| {
        win::wait(ms(6000), || {
            nap(60);
            (win::front() == w.h && shell::press(w.h, name)).then_some(())
        })
        .is_some()
    };
    let gone = pressed("Menu")
        && note().is_some_and(|n| empty(&n))
        && pressed("Delete note")
        && win::wait(ms(6000), || {
            nap(60);
            note().is_none_or(|n| n["deleted"] != 0).then_some(())
        })
        .is_some();
    win::to_front(before);
    println!(
        "{}",
        if gone {
            "the empty note is gone"
        } else {
            "the note is still there"
        }
    );
    Ok(gone)
}

/// Has Explorer run a command, and writes what it says to a file. This program can have been
/// started from inside a Store program; Windows then shows it that program's private copy of the
/// registry. Explorer sees the real one.
fn outside(a: &[String]) -> Fallible<bool> {
    let [command, file] = a.get(..2).ok_or("too few arguments")? else {
        return Err("too few arguments".into());
    };
    let done = format!("{file}.done");
    let _ = fs::remove_file(&done);
    let line = format!("/d /c \"({command}) > \"{file}\" 2>&1 & echo done > \"{done}\"\"");
    shell::Shell::new()?.start_hidden(Path::new("cmd.exe"), &line)?;
    let ran = win::wait(ms(20_000), || {
        nap(30);
        Path::new(&done).exists().then_some(())
    });
    let _ = fs::remove_file(&done);
    Ok(ran.is_some())
}

fn main() {
    // SAFETY: plain calls at the start of the program.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.first().map(String::as_str) {
        Some("run") => run(&args[1..]),
        Some("menu") => menu(&args[1..]),
        Some("outside") => outside(&args[1..]),
        Some("unmake") => unmake(&args[1..]),
        _ => Err("use: run, menu, outside or unmake".into()),
    };
    match done {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    }
}
