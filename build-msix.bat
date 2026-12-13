@echo off
setlocal EnableExtensions EnableDelayedExpansion
rem Desk & Folder Notes - make the Microsoft Store package (MSIX) from the release build.
rem Run build-release.bat first. Double-click this file afterwards.
rem The package is not signed: the Store signs it after you upload it in Partner Center.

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

set "EXE=src-tauri\target\release\%APP%.exe"
if not exist "!EXE!" (
  echo The release program was not found. Run build-release.bat first.
  goto :fail
)

rem Find MakeAppx.exe (part of the Windows SDK, installed with Visual Studio Build Tools).
set "MAKEAPPX="
set "KITS=%ProgramFiles(x86)%\Windows Kits\10\bin"
for /f "delims=" %%F in ('dir /b /s "!KITS!\makeappx.exe" 2^>nul') do (
  echo "%%F" | find /i "\x64\" >nul && set "MAKEAPPX=%%F"
)
if not defined MAKEAPPX (
  echo MakeAppx.exe was not found. Install the "Windows 10/11 SDK" with Visual Studio Build Tools.
  goto :fail
)
rem MakePri.exe sits in the same SDK folder as MakeAppx.exe.
for %%D in ("!MAKEAPPX!") do set "MAKEPRI=%%~dpDmakepri.exe"
if not exist "!MAKEPRI!" (
  echo MakePri.exe was not found next to MakeAppx.exe.
  goto :fail
)

echo.
echo === Making the Store package v!VER!.0 ===
echo.

if exist "msix\stage" rmdir /s /q "msix\stage"
mkdir "msix\stage" || goto :fail
copy /y "!EXE!" "msix\stage\%APP%.exe" >nul || goto :fail
xcopy "msix\Assets" "msix\stage\Assets\" /e /i /q /y >nul || goto :fail

rem Write the manifest with this version (the Store needs four numbers; the last stays 0).
if exist "msix\stage\AppxManifest.xml" del /f /q "msix\stage\AppxManifest.xml"
set "MV=!VER!.0"
for /f "usebackq delims=" %%L in ("msix\AppxManifest.xml") do (
  set "LINE=%%L"
  set "LINE=!LINE:@VERSION@=%MV%!"
  echo(!LINE!>>"msix\stage\AppxManifest.xml"
)

rem The logos come in several sizes: MakePri builds the resource index (resources.pri) that
rem lets Windows choose the right one.
if exist "msix\priconfig.xml" del /f /q "msix\priconfig.xml"
"!MAKEPRI!" createconfig /cf "msix\priconfig.xml" /dq en-US /o
if errorlevel 1 goto :fail
"!MAKEPRI!" new /pr "msix\stage" /cf "msix\priconfig.xml" /mn "msix\stage\AppxManifest.xml" /of "msix\stage\resources.pri" /o
if errorlevel 1 goto :fail
del /f /q "msix\priconfig.xml"

if not exist "Release" mkdir "Release"
set "OUT=Release\%APP%_!VER!_x64.msix"
if exist "!OUT!" del /f /q "!OUT!"
"!MAKEAPPX!" pack /d "msix\stage" /p "!OUT!" /o
if errorlevel 1 goto :fail

rmdir /s /q "msix\stage"
echo.
echo Done. Upload this file in Partner Center:
echo   !OUT!
echo.
pause
exit /b 0

:fail
echo.
echo The Store package could not be made. See the messages above.
pause
exit /b 1
