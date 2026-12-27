//! "New Desk & Folder Note" on the right-click menu, for the Microsoft Store package.
//!
//! Windows keeps the registry entries that a Store package makes to the package itself, so
//! Explorer never sees a right-click entry written there. The package manifest declares this
//! small component instead (msix/AppxManifest.xml). Explorer asks it for the command whenever
//! the background of a folder or of the desktop is right-clicked, on Windows 10 (1809 or later)
//! and on Windows 11, where it is in the main menu.
//!
//! Choosing the command hands the folder (or the desktop) over to the running program, or
//! starts the program with it.
#![cfg(windows)]

#[cfg(all(not(debug_assertions), not(target_feature = "crt-static")))]
compile_error!(
    "Build this from the shellext folder: .cargo/config.toml there keeps it free of the Visual C++ runtime"
);

#[path = "../../src-tauri/src/handover.rs"]
mod handover;
#[allow(dead_code)] // the program uses the rest
#[path = "../../src-tauri/src/package.rs"]
mod package;

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, E_POINTER, HWND, S_FALSE,
};
use windows::Win32::System::Com::{
    CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl, IServiceProvider,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl, IOleWindow};
use windows::Win32::System::SystemServices::SFGAO_FILESYSTEM;
use windows::Win32::UI::Shell::{
    ECF_DEFAULT, ECS_ENABLED, ECS_HIDDEN, IEnumExplorerCommand, IExplorerCommand,
    IExplorerCommand_Impl, IFolderView, IShellItem, IShellItemArray, SHStrDupW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetClassNameW, GetForegroundWindow,
};
use windows::core::{
    BOOL, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement, w,
};

/// Class id of the command (the same as in msix/AppxManifest.xml).
const CLSID_COMMAND: GUID = GUID::from_u128(0x456ac17e_510a_4970_ad39_fbf7b5c2d424);
/// The doubled ampersand shows as one in a Windows menu.
const TITLE: PCWSTR = w!("New Desk && Folder Note");

/// The command, for one opening of the menu.
#[implement(IExplorerCommand, IObjectWithSite, Agile = false)]
struct Command {
    /// The window the menu belongs to, as Explorer hands it over.
    site: RefCell<Option<IUnknown>>,
}

impl Command {
    /// The view of the folder (or the desktop) that was right-clicked.
    fn view(&self) -> Option<IFolderView> {
        let provider: IServiceProvider = self.site.borrow().as_ref()?.cast().ok()?;
        // SAFETY: plain COM call. The service (SID_SFolderView) has the id of its interface.
        unsafe { provider.QueryService(&IFolderView::IID).ok() }
    }

    /// The folder that was right-clicked: named by Explorer, or else taken from the view.
    fn folder(&self, items: Option<&IShellItemArray>) -> Option<IShellItem> {
        // SAFETY: plain COM calls on live interfaces.
        unsafe {
            items
                .filter(|i| i.GetCount().is_ok_and(|n| n > 0))
                .and_then(|i| i.GetItemAt(0).ok())
                .or_else(|| self.view()?.GetFolder().ok())
        }
    }

    /// Whether the desktop itself was right-clicked, not a window showing the Desktop folder.
    fn on_desktop(&self) -> bool {
        // SAFETY: the calls only read window information.
        unsafe {
            let window = self
                .view()
                .and_then(|v| v.cast::<IOleWindow>().ok())
                .and_then(|w| w.GetWindow().ok())
                .unwrap_or_else(|| GetForegroundWindow());
            is_desktop(window)
        }
    }
}

/// Whether a window is (part of) the desktop.
fn is_desktop(window: HWND) -> bool {
    let mut buf = [0u16; 32];
    // SAFETY: the buffer is valid for the length given; a stale handle only gives 0.
    let n = unsafe { GetClassNameW(GetAncestor(window, GA_ROOT), &mut buf) };
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    matches!(class.as_str(), "Progman" | "WorkerW")
}

/// Path of a folder; None for This PC and other places that are not on a disk.
fn path_of(folder: &IShellItem) -> Option<String> {
    // SAFETY: the returned string is copied and then freed as COM requires.
    unsafe {
        let p = folder.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

/// The program in the package's folder, where this component is as well.
fn program_beside() -> Option<PathBuf> {
    let mut module = Default::default();
    let mut buf = [0u16; 1024];
    // SAFETY: the address belongs to this component, and the buffer is valid for its length.
    let n = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(program_beside as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        GetModuleFileNameW(Some(module), &mut buf) as usize
    };
    let this = PathBuf::from(String::from_utf16_lossy(buf.get(..n)?));
    Some(this.parent()?.join(package::EXE_NAME))
}

/// Has the program carry out `args`: the running one, or a new one when there is none.
fn run(args: &[String]) -> Result<()> {
    if handover::send(package::RELEASE_ID, args) {
        return Ok(());
    }
    let started = [package::alias(), program_beside()]
        .into_iter()
        .flatten()
        .any(|exe| std::process::Command::new(exe).args(args).spawn().is_ok());
    if started { Ok(()) } else { Err(E_FAIL.into()) }
}

impl IExplorerCommand_Impl for Command_Impl {
    fn GetTitle(&self, _items: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        // SAFETY: a NUL-terminated literal; Explorer frees the copy.
        unsafe { SHStrDupW(TITLE) }
    }

    fn GetIcon(&self, _items: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        let exe = program_beside().ok_or(E_NOTIMPL)?;
        let icon = HSTRING::from(format!("{},0", exe.display()));
        // SAFETY: `icon` lives through the call; Explorer frees the copy.
        unsafe { SHStrDupW(&icon) }
    }

    fn GetToolTip(&self, _items: Ref<'_, IShellItemArray>) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_COMMAND)
    }

    fn GetState(&self, items: Ref<'_, IShellItemArray>, _ok_to_be_slow: BOOL) -> Result<u32> {
        // Notes belong to folders on a disk: not to This PC, Home or a search.
        let on_disk = self.folder(items.as_ref()).is_none_or(|f| {
            // SAFETY: plain COM call on a live interface.
            unsafe { f.GetAttributes(SFGAO_FILESYSTEM) }.is_ok_and(|a| a.0 != 0)
        });
        let shown = on_disk && package::menu_command_shown();
        Ok(if shown { ECS_ENABLED } else { ECS_HIDDEN }.0 as u32)
    }

    fn Invoke(&self, items: Ref<'_, IShellItemArray>, _bind: Ref<'_, IBindCtx>) -> Result<()> {
        let place = if self.on_desktop() {
            "--desktop".to_string()
        } else {
            self.folder(items.as_ref())
                .and_then(|f| path_of(&f))
                .ok_or(E_FAIL)?
        };
        run(&["--new-note".to_string(), place])
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

impl IObjectWithSite_Impl for Command_Impl {
    fn SetSite(&self, site: Ref<'_, IUnknown>) -> Result<()> {
        *self.site.borrow_mut() = site.as_ref().cloned();
        Ok(())
    }

    fn GetSite(&self, riid: *const GUID, object: *mut *mut c_void) -> Result<()> {
        match self.site.borrow().as_ref() {
            // SAFETY: Explorer passes valid pointers for the interface id and the result.
            Some(site) => unsafe { site.query(riid, object).ok() },
            None => Err(E_FAIL.into()),
        }
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        riid: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IUnknown = Command {
            site: RefCell::new(None),
        }
        .into();
        // SAFETY: COM passes valid pointers for the interface id and the result.
        unsafe { command.query(riid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    riid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: COM passes valid pointers.
    unsafe {
        if clsid.is_null() || riid.is_null() || object.is_null() {
            return E_POINTER;
        }
        *object = std::ptr::null_mut();
        if *clsid != CLSID_COMMAND {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IClassFactory = Factory.into();
        factory.query(riid, object)
    }
}

/// The process that hosts this component ends by itself, so it never unloads it early.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
