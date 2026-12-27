# Microsoft Store listing: Desk & Folder Notes

Everything to paste into Partner Center for the submission. Package steps are in
[docs/store-submission.md](docs/store-submission.md).

## 1. Product

| Field | Value |
|---|---|
| Product name | Desk & Folder Notes |
| Publisher display name | Vidyasagar Academy |
| Product type | MSIX (desktop app, full trust) |
| Category / subcategory | Productivity |
| Version | 1.1.0 (package version 1.1.0.0) |
| Price | Free |
| Store ID | 9PGVN0SVT79Q |
| Package identity name | VidyasagarAcademy.DeskFolderNotes |
| Languages | English (en-us) |
| Platform | Windows 10 version 1809 and later, Windows 11; PC (x64) |
| Package file | `Release\DeskFolderNotes_1.1.0_x64.msix` (made by `build-msix.bat`) |

## 2. Short description (up to 100 characters)

Sticky notes for your desktop, and a notes pane for every folder and drive. Works fully offline.

## 3. Description

Desk & Folder Notes lets you write your own notes for every folder and every drive on your PC, and
for your desktop too.

**A note for each and every folder and drive**
Open any folder or drive in File Explorer and a notes pane appears at the right edge of the window.
Write what the folder is for, what is inside, what to do next, or what must never be deleted. The notes
belong to that folder: open it again tomorrow, next month or after a restart, and its notes are there
beside the window. Folders without notes stay clean, and the pane follows its window when you move it,
resize it, minimise it or switch tabs. To start, right-click the empty background of a folder and
choose New Desk & Folder Note.

**Sticky notes on the desktop**
Right-click the desktop, choose New Desk & Folder Note, and a sticky note appears right there. Place
it, size it, and it stays where you left it, even after Windows restarts. Desktop notes sit behind your
windows, so they never get in your way.

**Colourful notes**
Give each note one of seven colours: yellow, green, pink, purple, blue, grey or charcoal. Colour your
notes by subject, by urgency or just for fun, and spot the one you need at a glance.

**Write the way you like**
Make text bold, italic, underlined or struck through, and make bulleted or numbered lists. Use the
right-click menu or the keyboard: Ctrl+B, Ctrl+I, Ctrl+U, Ctrl+T. In a folder pane, press Ctrl+Enter
to start the next note in the next colour. Notes are saved as you type, so there is no Save button.

**Find, keep and protect your notes**
- A notes list shows every note, with search across all of them.
- A deleted note goes to Recently deleted first. You can restore it, and it is removed for good only
  after 30 days.
- Automatic backup to a folder you choose, with dated copies, and a Restore button that brings back
  anything missing.

**Quiet, light and private**
- Lives in the system tray with no taskbar button, and can start with Windows.
- Uses almost no processor time when idle.
- Works completely offline: no account, no sign-in, no ads and no internet connection. Your notes stay on
  your computer.

Desk & Folder Notes is free, from Vidyasagar Academy. A built-in Help guide explains everything.

## 4. What's new in this version (release notes)

Version 1.1.0
- New Desk & Folder Note is now in the right-click menu of the desktop and of every folder as soon as
  the app is installed, on Windows 10 and Windows 11.
- The notes of a folder appear much faster when you open the folder.
- The cursor is already in a new note: right-click, choose New Desk & Folder Note, and type.
- Notes keep responding while the computer is busy with other work.
- After a restart your desktop notes come back quietly, and none of them opens for editing by itself.
- Smaller improvements and fixes.

## 5. Search terms (up to 7, each up to 30 characters)

1. sticky notes
2. desktop notes
3. folder notes
4. notes
5. memo
6. reminders
7. offline notes

## 6. Screenshots (PNG, 1920 x 1080)

| File | Caption |
|---|---|
| `store/screenshot-1-desktop-notes.png` | Colourful sticky notes on your desktop, with bold, italic, underline, strikethrough and lists. |
| `store/screenshot-2-folder-notes.png` | A notes pane beside every folder and drive in File Explorer. |

Store logo (1:1 box art, 600 x 600): `msix/Assets/Square150x150Logo.scale-400.png`.

## 7. Links and support

| Field | Value |
|---|---|
| Website | https://vsa.edu.in/software/ |
| Support contact | softinquiry@vsa.edu.in |
| Privacy policy URL | https://github.com/dsvakola/Desk-Folder-Notes/blob/main/privacy-policy.md |
| Copyright and trademark info | (c) Vidyasagar Academy. All rights reserved. |
| Developed by | Prof. Dattaraj S. Vidyasagar & Prof. Yash D. Vidyasagar, for Vidyasagar Academy |
| Licence terms | Freeware, all rights reserved (see `LICENSE`) |

## 8. Properties and age rating

- Collects personal information: No. No network access, no account, no analytics, no ads.
- Uses online features, user-generated content shared with others, purchases, violence or mature
  content: No.
- Expected age rating: 3+ / Everyone.
- Help: a built-in Help guide (F1 or the ? icon).
- System requirements: Windows 10 (1809) or Windows 11, 64-bit; Microsoft Edge WebView2 Runtime (part of
  Windows 11 and of current Windows 10).

## 9. Notes for certification

- Right-click an empty place on the desktop and choose **New Desk & Folder Note** (Windows 11: in the main
  menu; Windows 10: in the normal menu). A sticky note opens there.
- Right-click the empty background of any folder window and choose the same entry: a notes pane opens at
  the right edge of that window. Type in it; Ctrl+Enter starts another note in the next colour; right-click
  a note for colour, formatting and delete.
- Tray icon (bottom right): a left-click opens the notes list; the **?** icon opens Help; **i** opens About.
- Backup: in the notes list, **Back up now** writes a file to Documents\Desk and Folder Notes Backup.
- No sign-in, account or network is needed.

## 10. Restricted capabilities (justification)

**runFullTrust:** the program is a desktop (Win32) application written in Rust with the WebView2 control.
It needs full trust to place note windows on the desktop, to follow the position of File Explorer windows
so that the notes pane sits beside them, and to write its own data and backups.

No other restricted capability is used. The right-click command is declared in the package manifest
(`windows.fileExplorerContextMenus`), so Windows adds it with the app and removes it with the app.
