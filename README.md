# Desk & Folder Notes

Offline sticky notes for Windows: on the desktop, and in a notes pane beside Explorer folder windows.

_Earlier versions were called "Memory Notes". Notes and settings are brought over automatically on the first start._

- **Version:** 1.1.0
- **Developed by:** Prof. Dattaraj S. Vidyasagar & Prof. Yash D. Vidyasagar, for Vidyasagar Academy
- **Website:** https://vsa.edu.in/software/
- **Email:** softinquiry@vsa.edu.in
- **Licence:** Freeware, all rights reserved (see [LICENSE](LICENSE))

## Features

Desktop and tray:

- Lives in the system tray, with no taskbar button. Only one copy runs at a time.
- Starts with Windows (can be turned off from the tray or the Notes list).
- **New Desk & Folder Note** on the right-click menu of the desktop and of any folder background.
  The Microsoft Store version shows it directly in the Windows 11 and Windows 10 menu, through a small
  menu component (`shellext`). The installer and portable versions add it to the classic menu, which
  on Windows 11 is under **Show more options**. Installed per user, no administrator rights needed.
- Desktop notes with saved text (bold, italic, underline, strikethrough, bulleted and numbered lists),
  seven colours, size and position. Open notes come back where they were when the app starts or you
  sign in, and move onto a visible screen if their monitor is gone.
- Notes list with search, and Recently deleted (restore, delete permanently, emptied after 30 days).
- Notes list window, About box and a detailed Help guide, each with a status bar. Help (?) and
  About (i) are small icons in the notes list; Help is also in the tray menu and on F1.

Backup:

- All notes are copied to a backup folder the user chooses (default: Documents\Desk and Folder Notes Backup),
  as dated JSON files; the 30 newest are kept, and nothing is written when nothing changed.
- Automatic backup when a note is added (desktop or Explorer), when Windows signs out, restarts or
  shuts down, when the program exits, shortly after it starts, and every few minutes while notes change.
- **Back up now** and **Restore…** (merges missing and newer notes from a backup file; nothing is removed).
- The tray icon appears first at start-up: the notes list window is only built when first opened.

Explorer notes pane:

- Choose **New Desk & Folder Note** on a folder background and a transparent pane opens at the right edge
  of that Explorer window, full height. The folder's notes are shown in it as white strips, each
  with a coloured bar on the left.
- A new note has the cursor in it: just type. **Enter** starts a new line; **Ctrl+Enter** starts a new
  note below in the next colour.
  Ctrl+B / I / U / T format the text.
- Right-click a note for Cut, Copy, Paste, formatting, New note below, colour and Delete note.
  An emptied note is removed by itself.
- The pane follows its window when it is moved, resized, minimised or switched to another tab or
  folder, and shows only for folders that have notes. Closing and reopening a folder, or signing in
  again, brings its notes back.
- If there is no room beside the window (for example when it is maximised), Explorer is narrowed by
  the pane width and given back its size when the pane closes or the app exits.
- The watcher uses Windows accessibility events, not polling, so it uses almost no CPU when idle.

The full requirements are in [docs/requirements.md](docs/requirements.md).

## Privacy

Desk & Folder Notes is completely offline: no account, no sign-in, no network access.
See [privacy-policy.md](privacy-policy.md).

## Building from source

Requirements: Windows 10/11, Rust (stable, MSVC), Node.js with pnpm (`corepack enable`).

- Development: `pnpm install`, then `pnpm tauri dev`
- Release: double-click `build-release.bat`. The `Release` folder then holds
  `DeskFolderNotes_<version>_Setup.exe` (installer) and `DeskFolderNotes_<version>_Portable.exe`.
- Microsoft Store: after `build-release.bat`, double-click `build-msix.bat`. It builds the menu component
  in `shellext` and adds `DeskFolderNotes_<version>_x64.msix` to `Release`.
  See [docs/store-submission.md](docs/store-submission.md).

Built with Tauri v2, Rust and TypeScript.
