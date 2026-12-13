# Memory Notes

Offline sticky notes for Windows: on the desktop, and in a notes pane beside Explorer folder windows.

- **Version:** 0.5.0
- **Developed by:** Prof. Dattaraj S. Vidyasagar & Prof. Yash D. Vidyasagar, for Vidyasagar Academy
- **Website:** https://vsa.edu.in/software/
- **Email:** softinquiry@vsa.edu.in
- **Licence:** Freeware, all rights reserved (see [LICENSE](LICENSE))

## Features

Desktop and tray:

- Lives in the system tray, with no taskbar button. Only one copy runs at a time.
- Starts with Windows (can be turned off from the tray or the Notes list).
- **New Memory Note** on the right-click menu of the desktop and of any folder background.
  On Windows 11 it is under **Show more options**. Installed per user, no administrator rights needed.
- Desktop notes with saved text (bold, italic, underline, strikethrough, bulleted and numbered lists),
  seven colours, size and position. Open notes come back where they were when the app starts or you
  sign in, and move onto a visible screen if their monitor is gone.
- Notes list with search, and Recently deleted (restore, delete permanently, emptied after 30 days).
- Notes list window, About box and a detailed Help guide, each with a status bar. Help (?) and
  About (i) are small icons in the notes list; Help is also in the tray menu and on F1.

Backup:

- All notes are copied to a backup folder the user chooses (default: Documents\Memory Notes Backup),
  as dated JSON files; the 30 newest are kept, and nothing is written when nothing changed.
- Automatic backup when a note is added (desktop or Explorer), when Windows signs out, restarts or
  shuts down, when the program exits, shortly after it starts, and every few minutes while notes change.
- **Back up now** and **Restore…** (merges missing and newer notes from a backup file; nothing is removed).
- The tray icon appears first at start-up: the notes list window is only built when first opened.

Explorer notes pane:

- Choose **New Memory Note** on a folder background and a transparent pane opens at the right edge
  of that Explorer window, full height. The folder's notes are shown in it as white strips, each
  with a coloured bar on the left.
- Click and type. **Enter** starts a new line; **Ctrl+Enter** starts a new note below in the next colour.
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

Memory Notes is completely offline: no account, no sign-in, no network access.
See [privacy-policy.md](privacy-policy.md).

## Building from source

Requirements: Windows 10/11, Rust (stable, MSVC), Node.js with pnpm (`corepack enable`).

- Development: `pnpm install`, then `pnpm tauri dev`
- Release: double-click `build-release.bat`. The `Release` folder then holds
  `MemoryNotes_<version>_Setup.exe` (installer) and `MemoryNotes_<version>_Portable.exe`.

Built with Tauri v2, Rust and TypeScript.
