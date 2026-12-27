//! "New Desk & Folder Note" entries on the desktop and folder-background right-click menus.
//! Written under HKEY_CURRENT_USER only, so no administrator rights are needed.
//! On Windows 11 these appear under "Show more options" (the classic menu).
//!
//! The Microsoft Store version cannot do it this way: Windows keeps the registry entries of a
//! Store package to the package itself, so Explorer would never see them. Its manifest declares
//! the command instead (msix/AppxManifest.xml), and a small component (shellext) carries it out.

use crate::error::AppResult;
use crate::package;
use std::path::Path;

/// The doubled ampersand shows as one in a Windows menu (a single one marks a shortcut key).
pub const MENU_TEXT: &str = "New Desk && Folder Note";
pub const DESKTOP_KEY: &str = r"Software\Classes\DesktopBackground\Shell\DeskFolderNotes";
pub const FOLDER_KEY: &str = r"Software\Classes\Directory\Background\shell\DeskFolderNotes";
/// Entries made by the program's earlier name, removed when found.
const LEGACY_KEYS: [&str; 2] = [
    r"Software\Classes\DesktopBackground\Shell\MemoryNotes",
    r"Software\Classes\Directory\Background\shell\MemoryNotes",
];

/// Adds "New Desk & Folder Note" to the right-click menus, or takes it away.
pub fn apply(enabled: bool) -> AppResult<()> {
    if package::is_packaged() {
        package::show_menu_command(enabled)?;
        Ok(())
    } else if enabled {
        register(&package::launch_exe()?)
    } else {
        unregister()
    }
}

/// One registry value: key path under HKCU, value name ("" = default) and text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegValue {
    pub key: String,
    pub name: &'static str,
    pub data: String,
}

/// Every value that makes up both menu entries, for the given program path.
pub fn entries(exe: &Path) -> Vec<RegValue> {
    let exe = exe.display().to_string();
    // Unquoted, as Windows itself writes icon locations; the shell reads spaces in it fine.
    let icon = format!("{exe},0");
    let mut out = Vec::new();
    for (key, cmd) in [
        (DESKTOP_KEY, format!("\"{exe}\" --new-note --desktop")),
        (FOLDER_KEY, format!("\"{exe}\" --new-note \"%V\"")),
    ] {
        out.push(RegValue {
            key: key.into(),
            name: "",
            data: MENU_TEXT.into(),
        });
        out.push(RegValue {
            key: key.into(),
            name: "MUIVerb",
            data: MENU_TEXT.into(),
        });
        out.push(RegValue {
            key: key.into(),
            name: "Icon",
            data: icon.clone(),
        });
        out.push(RegValue {
            key: format!(r"{key}\command"),
            name: "",
            data: cmd,
        });
    }
    out
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::error::AppError;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteTreeW, RegSetKeyValueW,
    };
    use windows::core::{HSTRING, PCWSTR};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn register(exe: &Path) -> AppResult<()> {
        for v in entries(exe) {
            let key = HSTRING::from(v.key.as_str());
            let name = HSTRING::from(v.name);
            let data = wide(&v.data);
            // SAFETY: all pointers refer to live, NUL-terminated UTF-16 buffers.
            let rc = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &key,
                    &name,
                    REG_SZ.0,
                    Some(data.as_ptr().cast()),
                    (data.len() * 2) as u32,
                )
            };
            rc.ok()
                .map_err(|e| AppError::Registry(format!("{}: {}", v.key, e.message())))?;
        }
        refresh_shell_icons();
        Ok(())
    }

    /// Tells Explorer that registered icons changed, so the menu does not keep a stale icon.
    fn refresh_shell_icons() {
        use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        // SAFETY: a broadcast with no item pointers.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }

    pub fn unregister() -> AppResult<()> {
        delete_keys(&[DESKTOP_KEY, FOLDER_KEY])
    }

    /// Removes the entries of the earlier program name.
    pub fn remove_legacy() {
        let _ = delete_keys(&LEGACY_KEYS);
    }

    fn delete_keys(keys: &[&str]) -> AppResult<()> {
        for key in keys {
            let k = HSTRING::from(*key);
            // SAFETY: HSTRING stays alive for the call.
            let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr())) };
            if rc.is_err() && rc != ERROR_FILE_NOT_FOUND {
                return Err(AppError::Registry(format!(
                    "{key}: {}",
                    rc.to_hresult().message()
                )));
            }
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn register(_exe: &Path) -> AppResult<()> {
        Ok(())
    }
    pub fn unregister() -> AppResult<()> {
        Ok(())
    }
    pub fn remove_legacy() {}
}

pub use imp::remove_legacy;
use imp::{register, unregister};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn commands_quote_the_program_and_folder() {
        let exe = PathBuf::from(r"C:\Program Files\Desk and Folder Notes\DeskFolderNotes.exe");
        let e = entries(&exe);
        let desk = e
            .iter()
            .find(|v| v.key == format!(r"{DESKTOP_KEY}\command"))
            .unwrap();
        assert_eq!(
            desk.data,
            r#""C:\Program Files\Desk and Folder Notes\DeskFolderNotes.exe" --new-note --desktop"#
        );
        let folder = e
            .iter()
            .find(|v| v.key == format!(r"{FOLDER_KEY}\command"))
            .unwrap();
        assert_eq!(
            folder.data,
            r#""C:\Program Files\Desk and Folder Notes\DeskFolderNotes.exe" --new-note "%V""#
        );
    }

    #[test]
    fn both_entries_have_text_and_icon() {
        let e = entries(Path::new(r"C:\a.exe"));
        assert_eq!(e.len(), 8);
        for key in [DESKTOP_KEY, FOLDER_KEY] {
            assert!(
                e.iter()
                    .any(|v| v.key == key && v.name == "MUIVerb" && v.data == MENU_TEXT)
            );
            assert!(
                e.iter()
                    .any(|v| v.key == key && v.name == "Icon" && v.data == r"C:\a.exe,0")
            );
        }
    }

    #[test]
    fn keys_are_under_current_user_classes() {
        assert!(DESKTOP_KEY.starts_with(r"Software\Classes\"));
        assert!(FOLDER_KEY.starts_with(r"Software\Classes\"));
        assert!(
            DESKTOP_KEY.ends_with("DeskFolderNotes") && FOLDER_KEY.ends_with("DeskFolderNotes")
        );
    }
}
