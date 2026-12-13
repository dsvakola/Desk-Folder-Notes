@echo off
setlocal EnableExtensions EnableDelayedExpansion
rem Desk & Folder Notes - build the installer and portable EXE into the Release folder.
rem Double-click to run. Requires: Rust (MSVC), Node.js with pnpm (corepack enable).

cd /d "%~dp0"
set "APP=DeskFolderNotes"

for /f "tokens=2 delims=:" %%V in ('findstr /c:"\"version\"" "src-tauri\tauri.conf.json"') do (
  set "VER=%%V"
  goto :gotver
)
:gotver
set "VER=!VER:"=!"
set "VER=!VER:,=!"
set "VER=!VER: =!"
if "!VER!"=="" (
  echo Could not read the version from src-tauri\tauri.conf.json
  goto :fail
)
echo.
echo === Building %APP% v!VER! ===
echo.

call pnpm install --config.confirmModulesPurge=false
if errorlevel 1 goto :fail

call pnpm tauri build
if errorlevel 1 goto :fail

if not exist "Release" mkdir "Release"

set "SETUP="
for %%F in ("src-tauri\target\release\bundle\nsis\*_!VER!_*-setup.exe") do set "SETUP=%%~fF"
if not defined SETUP (
  echo The NSIS installer was not found.
  goto :fail
)
copy /y "!SETUP!" "Release\%APP%_!VER!_Setup.exe" >nul || goto :fail
set "EXE=src-tauri\target\release\%APP%.exe"
if not exist "!EXE!" set "EXE=src-tauri\target\release\desk-folder-notes.exe"
copy /y "!EXE!" "Release\%APP%_!VER!_Portable.exe" >nul || goto :fail

rem Keep only the version just built: remove older Setup and Portable files from Release.
rem Only these two file patterns inside Release are touched; nothing else is deleted.
for %%F in ("Release\%APP%_*_Setup.exe" "Release\%APP%_*_Portable.exe") do (
  if /i not "%%~nxF"=="%APP%_!VER!_Setup.exe" if /i not "%%~nxF"=="%APP%_!VER!_Portable.exe" (
    del /f /q "%%~fF" 2>nul
    if exist "%%~fF" (
      echo   Could not remove %%~nxF ^(is it still running?^)
    ) else (
      echo   Removed old %%~nxF
    )
  )
)

echo.
echo Done. Output:
echo   Release\%APP%_!VER!_Setup.exe
echo   Release\%APP%_!VER!_Portable.exe
echo.
pause
exit /b 0

:fail
echo.
echo Build failed. See the messages above.
pause
exit /b 1
