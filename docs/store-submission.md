# Microsoft Store submission: Desk & Folder Notes

Everything needed to submit the MSIX in Partner Center (product type "MSIX or PWA app").

## 1. Make the package

1. Double-click `build-release.bat` (builds the program).
2. Double-click `build-msix.bat`. It writes `Release\DeskFolderNotes_<version>_x64.msix`.
3. Upload that one file under **Packages** in the submission. It is not signed; the Store signs it.
4. The package version is `<version>.0` (for example `1.0.1.0`). The Store needs every new upload
   to have a higher version, and keeps the last number at 0.

Identity (already in `msix/AppxManifest.xml`, copied from Partner Center, Product identity):

| Field | Value |
|---|---|
| Package/Identity/Name | VidyasagarAcademy.DeskFolderNotes |
| Package/Identity/Publisher | CN=E5EAB892-17BA-4AC0-A205-3AE9F2BA13DD |
| Publisher display name | Vidyasagar Academy |
| Package family name | VidyasagarAcademy.DeskFolderNotes_z3tqm701my9nc |
| Store ID | 9PGVN0SVT79Q |

## 2. Store listing

- **Name:** Desk & Folder Notes
- **Category:** Productivity
- **Short description:** Offline sticky notes for your desktop and for every Explorer folder.
- **Description:**
  Desk & Folder Notes keeps your notes where you need them. Put sticky notes on the desktop, and give
  any folder its own notes pane beside its Explorer window. Right-click the desktop or the background
  of a folder and choose New Desk & Folder Note. Notes come back where you left them when the folder
  is opened again or when Windows starts.
  It works completely offline. There is no account, no sign-in and no internet connection. Your notes
  stay on your computer, with automatic backup to a folder you choose.
  Features: seven note colours; bold, italic, underline, strikethrough and lists; a notes list with
  search and Recently deleted; automatic backup and restore; tray icon only, no taskbar button;
  starts with Windows; built-in Help guide.
- **Keywords:** sticky notes, notes, desktop notes, folder notes, memo, reminders, offline, Explorer
- **Website:** https://vsa.edu.in/software/
- **Support email:** softinquiry@vsa.edu.in
- **Privacy policy URL:** https://github.com/dsvakola/Desk-Folder-Notes/blob/main/privacy-policy.md
- **Licence terms:** `LICENSE` (freeware, all rights reserved). Price: free.
- **Age rating questionnaire:** no user-generated content shared with others, no online features,
  no purchases, no violence or mature content. Expected rating: 3+ / Everyone.
- **Screenshots (1366 x 768 or larger):** the desktop with two notes; an Explorer folder with its
  notes pane; the notes list; the Backup section; the Help window.
- **Store logos:** use `msix/Assets/Square150x150Logo.scale-400.png` (600 x 600) as the 1:1 box art.

## 3. Restricted capabilities (justification text for Partner Center)

**runFullTrust**
The program is a desktop (Win32) application written in Rust with the WebView2 control. It needs full
trust to place note windows on the desktop, to follow the position of Explorer windows (so the notes
pane sits beside them), and to write its own data and backups.

**unvirtualizedResources**
The program adds a "New Desk & Folder Note" command to the Windows desktop and folder right-click menu
(HKEY_CURRENT_USER\Software\Classes\DesktopBackground and \Directory\Background) and a start-up entry,
both created only for the current user and removable from the program's own settings. Windows Explorer
must see these registry keys, so registry virtualization is turned off for this package
(`RegistryWriteVirtualization` = disabled). The program does not write anywhere else outside its own
data folder and the backup folder the user chooses.

## 4. Notes for certification testers

- Windows 11: right-click the desktop, choose **Show more options**, then **New Desk & Folder Note**.
- Right-click the empty background of any folder window, choose the same entry. A notes pane opens at
  the right edge of that window; type in it; Ctrl+Enter starts another note.
- Tray icon (bottom right): left-click opens the notes list; the **?** icon opens Help, **i** opens About.
- Backup: in the notes list, **Back up now** writes a file to Documents\Desk and Folder Notes Backup.
- No sign-in or network is needed. The program needs the Microsoft Edge WebView2 Runtime, which is part
  of Windows 11 and of current Windows 10.

## 5. Before the first upload, check once on a PC

1. Install the MSIX (it must be signed for a local test; Partner Center's flight/test option can be used
   instead of signing yourself).
2. Confirm: the tray icon appears; the right-click entry works from the desktop and from a folder;
   **Start with Windows** keeps working after a restart; **Back up now** creates a file.
3. Uninstall: the right-click entry is left behind if it is still switched on. Turn off
   **Show in right-click menu** in the notes list before removing the Store version.

## 6. Moving from "Memory Notes"

The first start of this version copies the notes and settings of the earlier "Memory Notes" and removes
its old right-click and start-up entries. The earlier version can then be uninstalled.
