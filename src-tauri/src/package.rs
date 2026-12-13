//! Running as a Microsoft Store (MSIX) package or as a normal program.
//!
//! The Store package runs from a read-only folder whose name changes with every version, so the
//! right-click and start-up entries must point at the package's program alias instead, which
//! stays the same.

use std::path::PathBuf;

/// File name of the program, also the Store package's program alias.
pub const EXE_NAME: &str = "DeskFolderNotes.exe";

/// True when started from the Microsoft Store package.
#[cfg(windows)]
pub fn is_packaged() -> bool {
    use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    let mut len = 0u32;
    // SAFETY: asks only for the length of the package name; no buffer is given.
    let rc = unsafe { GetCurrentPackageFullName(&mut len, None) };
    rc != APPMODEL_ERROR_NO_PACKAGE
}

#[cfg(not(windows))]
pub fn is_packaged() -> bool {
    false
}

/// The program path to put in right-click and start-up entries.
pub fn launch_exe() -> std::io::Result<PathBuf> {
    if is_packaged()
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        return Ok(PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join(EXE_NAME));
    }
    std::env::current_exe()
}
