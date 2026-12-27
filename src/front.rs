//! A program in front that does not respond, as one that is busy with its own work.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, SW_SHOW,
    ShowWindow, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

pub struct Stuck {
    window: Arc<AtomicIsize>,
    block: Arc<AtomicBool>,
    end: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Stuck {
    /// Opens the window; it still responds until `block` is called.
    pub fn open(x: i32, y: i32) -> Self {
        let window = Arc::new(AtomicIsize::new(0));
        let block = Arc::new(AtomicBool::new(false));
        let end = Arc::new(AtomicBool::new(false));
        let (w, b, e) = (window.clone(), block.clone(), end.clone());
        let thread = std::thread::spawn(move || {
            // SAFETY: a plain window with its own message loop on this thread.
            unsafe {
                let Ok(h) = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!("A busy program"),
                    WS_OVERLAPPEDWINDOW,
                    x,
                    y,
                    420,
                    160,
                    None,
                    None,
                    None,
                    None,
                ) else {
                    return;
                };
                let _ = ShowWindow(h, SW_SHOW);
                w.store(h.0 as isize, Ordering::Release);
                let mut m = MSG::default();
                while !e.load(Ordering::Relaxed) {
                    if !b.load(Ordering::Relaxed) {
                        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&m);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                let _ = DestroyWindow(h);
            }
        });
        let t0 = Instant::now();
        while window.load(Ordering::Acquire) == 0 && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(5));
        }
        Self {
            window,
            block,
            end,
            thread: Some(thread),
        }
    }

    pub fn window(&self) -> isize {
        self.window.load(Ordering::Acquire)
    }

    /// From now on the window does not answer any more.
    pub fn block(&self) {
        self.block.store(true, Ordering::Relaxed);
    }
}

impl Drop for Stuck {
    fn drop(&mut self) {
        self.end.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
