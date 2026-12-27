//! Running as a Microsoft Store (MSIX) package or as a normal program. The package's menu
//! component (shellext) is built with this file as well.
//!
//! The Store package runs from a read-only folder whose name changes with every version, so the
//! right-click and start-up entries must point at the package's program alias instead, which
//! stays the same.

use std::path::{Path, PathBuf};

/// Identifier of the program as it is released (tauri.conf.json). A build under another one is
/// for testing: it keeps its own notes, and must leave the right-click and start-up entries of
/// the installed program alone.
pub const RELEASE_ID: &str = "com.vidyasagaracademy.desk-folder-notes";
/// File name of the program, also the Store package's program alias.
pub const EXE_NAME: &str = "DeskFolderNotes.exe";
/// The Store package's right-click command is hidden while a file of this name exists in the
/// package's own data folder.
const MENU_OFF: &str = "menu-off";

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

/// Name of the package's family, which its data folder is called after.
#[cfg(windows)]
fn family_name() -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
    use windows::core::PWSTR;
    let mut buf = [0u16; 128];
    let mut len = buf.len() as u32;
    // SAFETY: the buffer is valid for the length given.
    unsafe { GetCurrentPackageFamilyName(&mut len, Some(PWSTR(buf.as_mut_ptr()))) }
        .ok()
        .ok()?;
    // The length includes the closing zero.
    let name = buf.get(..(len as usize).checked_sub(1)?)?;
    String::from_utf16(name).ok()
}

#[cfg(not(windows))]
fn family_name() -> Option<String> {
    None
}

/// The package's own data folder.
fn data_folder() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("Packages")
            .join(family_name()?)
            .join("LocalState"),
    )
}

/// Shows or hides the Store package's right-click command. The package declares the command
/// itself, so it is always there; its menu component asks for this switch.
pub fn show_menu_command(on: bool) -> std::io::Result<()> {
    set_mark(&data_folder().ok_or(std::io::ErrorKind::NotFound)?, on)
}

/// Whether the Store package's right-click command is to be shown.
#[allow(dead_code)] // asked by the menu component only
pub fn menu_command_shown() -> bool {
    !data_folder().is_some_and(|f| f.join(MENU_OFF).exists())
}

/// Removes the mark in `folder` (command shown), or makes it (command hidden).
fn set_mark(folder: &Path, shown: bool) -> std::io::Result<()> {
    let mark = folder.join(MENU_OFF);
    if !shown {
        std::fs::create_dir_all(folder)?;
        return std::fs::write(mark, b"");
    }
    match std::fs::remove_file(mark) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The package's program alias (Windows has no other fixed path for a Store program).
pub fn alias() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join(EXE_NAME),
    )
}

/// The program path to put in right-click and start-up entries.
pub fn launch_exe() -> std::io::Result<PathBuf> {
    match alias() {
        Some(alias) if is_packaged() => Ok(alias),
        _ => std::env::current_exe(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_hides_the_command_and_goes_again() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("LocalState");
        // Shown from the start: there is nothing to remove, which is fine.
        set_mark(&folder, true).unwrap();
        set_mark(&folder, false).unwrap();
        assert!(folder.join(MENU_OFF).exists());
        set_mark(&folder, false).unwrap();
        set_mark(&folder, true).unwrap();
        assert!(!folder.join(MENU_OFF).exists());
    }
}
