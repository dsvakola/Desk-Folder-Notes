//! A line on top of the screen that tells the person at the PC what is going on.

use std::sync::mpsc;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, MSG,
    PostThreadMessageW, SM_CXSCREEN, SW_SHOWNOACTIVATE, SendMessageW, ShowWindow, WINDOW_STYLE,
    WM_QUIT, WM_SETFONT, WS_BORDER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, w};

pub struct Notice(u32);

impl Notice {
    pub fn show(text: &str) -> Self {
        const SS_CENTER: u32 = 1;
        let (tx, rx) = mpsc::channel();
        let text = HSTRING::from(format!("\n{text}"));
        std::thread::spawn(move || {
            // SAFETY: a plain window with its own message loop on this thread.
            unsafe {
                let dpi = GetDpiForSystem() as i32;
                let (w, h) = (760 * dpi / 96, 78 * dpi / 96);
                let font = CreateFontW(
                    -(11 * dpi / 72),
                    0,
                    0,
                    0,
                    600,
                    0,
                    0,
                    0,
                    FONT_CHARSET(1),
                    FONT_OUTPUT_PRECISION(0),
                    FONT_CLIP_PRECISION(0),
                    FONT_QUALITY(5),
                    0,
                    w!("Segoe UI"),
                );
                let window = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                    w!("STATIC"),
                    &text,
                    WS_POPUP | WS_BORDER | WINDOW_STYLE(SS_CENTER),
                    (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
                    0,
                    w,
                    h,
                    None,
                    None,
                    None,
                    None,
                );
                let _ = tx.send(GetCurrentThreadId());
                let Ok(window) = window else { return };
                SendMessageW(
                    window,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    DispatchMessageW(&m);
                }
                let _ = DestroyWindow(window);
            }
        });
        Self(rx.recv().unwrap_or(0))
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        // SAFETY: ends the loop of the thread above.
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}
