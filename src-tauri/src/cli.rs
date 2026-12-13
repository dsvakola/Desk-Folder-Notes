//! Command-line arguments used by the right-click menu entries and autostart.

/// Where a new note was requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteTarget {
    Desktop,
    Folder(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Plain start (or a second start): nothing extra to do.
    None,
    /// Started by Windows at sign-in.
    Autostart,
    /// "New Desk & Folder Note" from a right-click menu.
    NewNote(NoteTarget),
    /// Close the running program (used by the uninstaller).
    Quit,
}

pub const ARG_NEW_NOTE: &str = "--new-note";
pub const ARG_DESKTOP: &str = "--desktop";
pub const ARG_AUTOSTART: &str = "--autostart";
pub const ARG_QUIT: &str = "--quit";

/// Parses the process arguments. The first item is the program path.
pub fn parse<S: AsRef<str>>(args: &[S]) -> Action {
    let args: Vec<&str> = args.iter().skip(1).map(|a| a.as_ref()).collect();
    if args.contains(&ARG_QUIT) {
        return Action::Quit;
    }
    if let Some(i) = args.iter().position(|a| *a == ARG_NEW_NOTE) {
        return match args.get(i + 1).map(|s| s.trim()) {
            Some(ARG_DESKTOP) | None | Some("") => Action::NewNote(NoteTarget::Desktop),
            Some(path) => Action::NewNote(NoteTarget::Folder(clean_path(path))),
        };
    }
    if args.contains(&ARG_AUTOSTART) {
        return Action::Autostart;
    }
    Action::None
}

/// Removes stray quotes and a trailing backslash (except on a drive root such as `C:\`).
/// Windows hands `"E:\"` over as `E:"` (the backslash escapes the quote), so a bare
/// drive letter gets its backslash back.
fn clean_path(p: &str) -> String {
    let p = p.trim().trim_matches('"');
    if is_bare_drive(p) {
        format!("{p}\\")
    } else if p.len() > 3 && p.ends_with('\\') {
        p.trim_end_matches('\\').to_string()
    } else {
        p.to_string()
    }
}

fn is_bare_drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_args() {
        assert_eq!(parse(&["app.exe"]), Action::None);
    }

    #[test]
    fn quit() {
        assert_eq!(parse(&["app.exe", "--quit"]), Action::Quit);
    }

    #[test]
    fn autostart() {
        assert_eq!(parse(&["app.exe", "--autostart"]), Action::Autostart);
    }

    #[test]
    fn desktop_note() {
        assert_eq!(
            parse(&["app.exe", "--new-note", "--desktop"]),
            Action::NewNote(NoteTarget::Desktop)
        );
    }

    #[test]
    fn folder_note() {
        assert_eq!(
            parse(&["app.exe", "--new-note", r"C:\Users\Prof\Documents\"]),
            Action::NewNote(NoteTarget::Folder(r"C:\Users\Prof\Documents".into()))
        );
    }

    #[test]
    fn drive_root_keeps_backslash() {
        assert_eq!(
            parse(&["app.exe", "--new-note", r"D:\"]),
            Action::NewNote(NoteTarget::Folder(r"D:\".into()))
        );
    }

    #[test]
    fn drive_root_with_escaped_quote() {
        // What Windows passes for `"E:\"` on the command line.
        assert_eq!(
            parse(&["app.exe", "--new-note", "E:\""]),
            Action::NewNote(NoteTarget::Folder(r"E:\".into()))
        );
    }

    #[test]
    fn folder_with_spaces_and_quotes() {
        assert_eq!(
            parse(&["app.exe", "--new-note", "\"E:\\My Files\""]),
            Action::NewNote(NoteTarget::Folder(r"E:\My Files".into()))
        );
    }

    #[test]
    fn new_note_without_target_is_desktop() {
        assert_eq!(
            parse(&["app.exe", "--new-note"]),
            Action::NewNote(NoteTarget::Desktop)
        );
    }
}
