# Memory Notes

Offline sticky notes for Windows: on the desktop and inside Explorer folders.

- **Version:** 0.0.5 (development)
- **Developed by:** Prof. Dattaraj S. Vidyasagar & Prof. Yash D. Vidyasagar, for Vidyasagar Academy
- **Website:** https://vsa.edu.in/software/
- **Email:** softinquiry@vsa.edu.in
- **License:** GPL-3.0-only

## Features

Available now (Phase 1):

- Lives in the system tray, with no taskbar button. Only one copy runs at a time.
- Starts with Windows (can be turned off from the tray or the Notes list).
- **New Memory Note** on the right-click menu of the desktop and of any folder background.
  On Windows 11 it is under **Show more options**. Installed per user, no administrator rights needed.
- Notes list window and About box, each with a status bar.

Available now (Phase 2):

- Desktop notes with saved text (bold, italic, underline, strikethrough, bulleted and numbered lists), seven colours, size and position. Open notes come back where they were when the app starts or you sign in, and move onto a visible screen if their monitor is gone.
- Notes list with search, and Recently deleted (restore, delete permanently, emptied after 30 days).

Planned:

- Phase 3: notes anchored to Explorer folder windows, restored when the folder is reopened and
  rearranged when the window is resized.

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
