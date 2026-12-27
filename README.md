# Check on a real PC

Tests Desk & Folder Notes on a Windows PC the way a user works with it: it opens folder windows,
makes notes, types, uses the right-click menus, and measures how long everything takes. It also
compares with an earlier version, and repeats the tests while the computer is very busy.

It works with test copies of the program that keep their own notes, on its own test folders.
The installed program, its notes, its menu entries and the project folder are not touched.

    git clone --branch pc-check https://github.com/dsvakola/Desk-Folder-Notes "%TEMP%\dfn-check\tools"
    powershell -ExecutionPolicy Bypass -File "%TEMP%\dfn-check\tools\run.ps1" -Step build

Then the steps `test`, `old`, `new`, `menu` and `clean`, see `run.ps1`. During `old`, `new` and
`menu` the mouse and the keyboard must be left alone; a line at the top of the screen says so.
