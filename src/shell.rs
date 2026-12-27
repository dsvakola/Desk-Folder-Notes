//! Explorer: its windows, starting a program the way its menu does, and its right-click menu.

use std::path::Path;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern, TreeScope_Descendants,
    UIA_InvokePatternId, UIA_ListControlTypeId, UIA_NamePropertyId, UIA_PaneControlTypeId,
};
use windows::Win32::UI::Shell::{
    CMF_EXPLORE, CMF_NORMAL, CSIDL_DESKTOP, IContextMenu, IShellBrowser, IShellDispatch,
    IShellDispatch2, IShellFolder, IShellFolderViewDual, IShellView, IShellWindows, IWebBrowser2,
    SHBindToObject, SHGetDesktopFolder, SHParseDisplayName, SVGIO_BACKGROUND, SWC_DESKTOP,
    SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuStringW, MF_BYPOSITION,
};
use windows::core::{BSTR, GUID, HSTRING, Interface, Result};

const SID_TOP_LEVEL_BROWSER: GUID = GUID::from_u128(0x4c96be40_915c_11cf_99d3_00aa004ae837);

pub struct Folder {
    pub h: isize,
    pub url: String,
    pub browser: IWebBrowser2,
}

pub struct Shell {
    windows: IShellWindows,
}

impl Shell {
    pub fn new() -> Result<Self> {
        // SAFETY: COM is initialised on this thread.
        let windows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)? };
        Ok(Self { windows })
    }

    /// The folder windows (one entry for every tab).
    pub fn folders(&self) -> Vec<Folder> {
        let mut out = Vec::new();
        // SAFETY: COM calls on this thread.
        unsafe {
            for i in 0..self.windows.Count().unwrap_or(0) {
                let Ok(d) = self.windows.Item(&VARIANT::from(i)) else {
                    continue;
                };
                let Ok(browser) = d.cast::<IWebBrowser2>() else {
                    continue;
                };
                out.push(Folder {
                    h: browser.HWND().map_or(0, |h| h.0),
                    url: browser
                        .LocationURL()
                        .map(|u| u.to_string())
                        .unwrap_or_default(),
                    browser,
                });
            }
        }
        out
    }

    /// The window that shows a test folder.
    pub fn showing(&self, folder: &Path) -> Option<Folder> {
        let tail = format!(
            "/folders/{}",
            folder.file_name().unwrap_or_default().to_string_lossy()
        );
        self.folders()
            .into_iter()
            .find(|f| f.url.to_lowercase().ends_with(&tail.to_lowercase()))
    }

    /// Closes the tabs that show test folders (a window goes with its last tab).
    pub fn close_tests(&self) {
        for f in self.folders() {
            if f.url.to_lowercase().contains("/dfn-check/folders/") {
                // SAFETY: COM call on this thread.
                unsafe {
                    let _ = f.browser.Quit();
                }
            }
        }
    }

    /// Goes to another folder in the same tab.
    pub fn go(&self, from: &Folder, to: &Path) -> Result<()> {
        let url = VARIANT::from(BSTR::from(to.to_string_lossy().as_ref()));
        // Explorer is another process: every argument has to be there, if only empty.
        let none = VARIANT::default();
        let no = Some(&raw const none);
        // SAFETY: COM call on this thread; the values live through it.
        unsafe { from.browser.Navigate2(&url, no, no, no, no) }
    }

    /// Explorer's own scripting object: what it starts is started by Explorer itself.
    fn explorer(&self) -> Result<IDispatch> {
        let mut h = 0;
        // SAFETY: COM calls on this thread.
        unsafe {
            let desktop = self.windows.FindWindowSW(
                &VARIANT::from(CSIDL_DESKTOP as i32),
                &VARIANT::default(),
                SWC_DESKTOP,
                &mut h,
                SWFO_NEEDDISPATCH,
            )?;
            let browser: IShellBrowser = desktop
                .cast::<IServiceProvider>()?
                .QueryService(&SID_TOP_LEVEL_BROWSER)?;
            let view = browser.QueryActiveShellView()?;
            let item: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
            item.cast::<IShellFolderViewDual>()?.Application()
        }
    }

    /// Starts a program from inside Explorer, as a click in its right-click menu does.
    pub fn start(&self, exe: &Path, args: &str) -> Result<()> {
        self.execute(exe, args, 1)
    }

    /// The same without a window.
    pub fn start_hidden(&self, exe: &Path, args: &str) -> Result<()> {
        self.execute(exe, args, 0)
    }

    fn execute(&self, exe: &Path, args: &str, show: i32) -> Result<()> {
        // SAFETY: COM call on this thread.
        unsafe {
            self.explorer()?.cast::<IShellDispatch2>()?.ShellExecute(
                &BSTR::from(exe.to_string_lossy().as_ref()),
                &VARIANT::from(args),
                &VARIANT::default(),
                &VARIANT::from("open"),
                &VARIANT::from(show),
            )
        }
    }

    /// Clears the desktop, or puts the windows back.
    pub fn clear_desktop(&self, clear: bool) -> Result<()> {
        // SAFETY: COM call on this thread.
        unsafe {
            let d = self.explorer()?.cast::<IShellDispatch>()?;
            if clear {
                d.MinimizeAll()
            } else {
                d.UndoMinimizeALL()
            }
        }
    }

    /// The list of files inside a folder window.
    pub fn view_area(&self, f: &Folder) -> Option<crate::win::Area> {
        // SAFETY: COM calls on this thread.
        unsafe {
            let browser: IShellBrowser = f
                .browser
                .cast::<IServiceProvider>()
                .ok()?
                .QueryService(&SID_TOP_LEVEL_BROWSER)
                .ok()?;
            let view: IShellView = browser.QueryActiveShellView().ok()?;
            Some(crate::win::area_of(view.GetWindow().ok()?.0 as isize))
        }
    }
}

/// The entries that the shell puts into the right-click menu of an empty place in a folder
/// (None: the desktop).
pub fn background_menu(folder: Option<&Path>) -> Result<Vec<String>> {
    let mut out = Vec::new();
    // SAFETY: COM and menu calls on this thread; the menu is freed below.
    unsafe {
        let desktop: IShellFolder = SHGetDesktopFolder()?;
        let place = match folder {
            None => desktop,
            Some(p) => {
                let mut id = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(p.as_os_str()), None, &mut id, 0, None)?;
                SHBindToObject(None, id, None)?
            }
        };
        let cm: IContextMenu =
            place.CreateViewObject(windows::Win32::Foundation::HWND::default())?;
        let menu = CreatePopupMenu()?;
        cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE)
            .ok()?;
        for i in 0..GetMenuItemCount(Some(menu)).max(0) {
            let mut b = [0u16; 256];
            let n = GetMenuStringW(menu, i as u32, Some(&mut b), MF_BYPOSITION);
            if n > 0 {
                out.push(String::from_utf16_lossy(&b[..n as usize]));
            }
        }
        let _ = DestroyMenu(menu);
    }
    Ok(out)
}

/// Whether a place on the desktop holds no icon.
pub fn empty_place(p: (i32, i32)) -> bool {
    // SAFETY: UI Automation calls on this thread.
    unsafe {
        let Ok(uia) =
            CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        uia.ElementFromPoint(windows::Win32::Foundation::POINT { x: p.0, y: p.1 })
            .and_then(|e| e.CurrentControlType())
            .is_ok_and(|t| t == UIA_ListControlTypeId || t == UIA_PaneControlTypeId)
    }
}

/// Presses the button with this name in a window. False when there is none.
pub fn press(window: isize, name: &str) -> bool {
    let press = || -> Result<()> {
        // SAFETY: UI Automation calls on this thread.
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let wanted = uia.CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name))?;
            uia.ElementFromHandle(crate::win::hwnd(window))?
                .FindFirst(TreeScope_Descendants, &wanted)?
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?
                .Invoke()
        }
    };
    press().is_ok()
}

/// Where a named entry is on screen, inside one of these windows.
pub fn find_named(windows: &[isize], name: &str) -> Option<crate::win::Area> {
    // SAFETY: UI Automation calls on this thread.
    unsafe {
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let wanted = uia
            .CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(name))
            .ok()?;
        for h in windows {
            let Ok(root) = uia.ElementFromHandle(crate::win::hwnd(*h)) else {
                continue;
            };
            let Ok(el) = root.FindFirst(TreeScope_Descendants, &wanted) else {
                continue;
            };
            let r: RECT = el.CurrentBoundingRectangle().ok()?;
            if r.right > r.left {
                return Some(crate::win::Area {
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                });
            }
        }
    }
    None
}
