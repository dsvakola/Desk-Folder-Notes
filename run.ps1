# Checks Desk & Folder Notes on a real PC with test copies of the program that keep their own
# notes. Nothing of the installed program, its notes, its menu entries or the project folder is
# touched. Everything it makes is below -Root, except the test copies' own data folders
# (names ending in .check-new and .check-old) and, for a minute, a test package.
#
#   run.ps1 -Step build    get the source and build the test copies (new and old version)
#   run.ps1 -Step test     cargo test of the new version
#   run.ps1 -Step old      measure the old version (about 3 minutes, uses the screen)
#   run.ps1 -Step new      check the new version (about 5 minutes, uses the screen; -Short: 3)
#   run.ps1 -Step hands    typing at once and right-clicks at all moments (2 minutes, uses the screen)
#   run.ps1 -Step menu     the right-click entry of the Store version, as a test package
#   run.ps1 -Step clean    remove everything again
param(
  [Parameter(Mandatory = $true)]
  [ValidateSet('build', 'test', 'old', 'new', 'hands', 'menu', 'clean')]
  [string]$Step,
  [string]$Root = (Join-Path $env:TEMP 'dfn-check'),
  [string]$Out = '',
  # Fewer rounds and one start only: about 3 minutes.
  [switch]$Short
)
$ErrorActionPreference = 'Stop'
$repo = 'https://github.com/dsvakola/Desk-Folder-Notes'
$branch = 'v1.1.0-fine-tuning'
$oldCommit = '095946c'
$id = 'com.vidyasagaracademy.desk-folder-notes.check-'
$testPackage = 'VidyasagarAcademy.DeskFolderNotes.Check'
$tools = $PSScriptRoot
$checker = Join-Path $tools 'target\release\dfn-check.exe'
New-Item -ItemType Directory -Force $Root | Out-Null
# TEMP can be given in its short form (SENIOR~1): use the full name everywhere.
$Root = [IO.Path]::GetFullPath($Root)
if (-not $Out) { $Out = Join-Path $Root 'results' }
New-Item -ItemType Directory -Force $Out | Out-Null

function Start-Logged([string]$Name, [string]$Folder, [string]$Line) {
  $log = Join-Path $Root "$Name.log"
  $script = Join-Path $Root "$Name.cmd"
  Set-Content -LiteralPath $script -Encoding ascii -Value @('@echo off', "cd /d `"$Folder`"", "($Line) > `"$log`" 2>&1", 'exit /b %errorlevel%')
  $p = Start-Process -FilePath $script -WindowStyle Hidden -PassThru
  $null = $p.Handle
  return [pscustomobject]@{ Name = $Name; Process = $p; Log = $log }
}

function Wait-Logged($Job) {
  $Job.Process.WaitForExit()
  if ($Job.Process.ExitCode -ne 0) {
    Write-Output "FAILED: $($Job.Name) (exit code $($Job.Process.ExitCode)). End of its log:"
    Get-Content -LiteralPath $Job.Log -Tail 40
    exit 1
  }
  Write-Output "done: $($Job.Name)"
}

# What the test must leave as it is: the menu and start-up entries of the installed program.
# Explorer reads them out: a program started from inside a Store program sees a private copy.
function Get-Entries {
  $file = Join-Path $Root 'entries.txt'
  $ask = foreach ($k in 'HKCU\Software\Classes\Directory\Background\shell', 'HKCU\Software\Classes\DesktopBackground\Shell', 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run') {
    "reg query $k /s"
  }
  & $checker outside ($ask -join ' & ') $file
  if ($LASTEXITCODE -ne 0) { throw 'Explorer did not read out the registry entries' }
  Get-Content -LiteralPath $file
  Get-ScheduledTask | Where-Object { $_.TaskName -like '*Notes*' } | ForEach-Object {
    "$($_.TaskPath)$($_.TaskName) | $($_.Actions.Execute) | $($_.Actions.Arguments) | $($_.Settings.Enabled)"
  }
}

function Compare-Entries($Before) {
  $after = @(Get-Entries)
  $diff = Compare-Object @($Before) $after
  if ($diff) {
    Write-Output 'WARNING: menu or start-up entries changed:'
    $diff | Format-Table -AutoSize | Out-String -Width 300
  } else {
    Write-Output 'menu and start-up entries of the installed program: unchanged'
  }
}

switch ($Step) {
  'build' {
    # The builds give way to whatever the user is doing.
    (Get-Process -Id $PID).PriorityClass = 'BelowNormal'
    $env:CARGO_TARGET_DIR = Join-Path $Root 'target'
    $new = Join-Path $Root 'new'
    $old = Join-Path $Root 'old'
    if (-not (Test-Path (Join-Path $new '.git'))) {
      cmd /c "git clone --quiet --branch $branch $repo `"$new`" 2>&1"
    } else {
      cmd /c "git -C `"$new`" fetch --quiet origin 2>&1 && git -C `"$new`" reset --quiet --hard origin/$branch 2>&1"
    }
    if ($LASTEXITCODE -ne 0) { throw 'the source could not be fetched' }
    Write-Output "new version: $(git -C $new log -1 --format='%h %s')"
    $jobs = @()
    $env:CARGO_TARGET_DIR = $null
    $jobs += Start-Logged 'checker' $tools 'cargo build --release'
    $env:CARGO_TARGET_DIR = Join-Path $Root 'target'
    foreach ($v in 'new', 'old') {
      Set-Content -LiteralPath (Join-Path $Root "$v.json") -Encoding ascii -Value "{`"identifier`":`"$id$v`"}"
    }
    $build = {
      param($v)
      $exe = Join-Path $Root "$v.exe"
      $j = Start-Logged "build-$v" (Join-Path $Root $v) "call pnpm install --frozen-lockfile --config.confirmModulesPurge=false && call pnpm tauri build --no-bundle --config `"$Root\$v.json`""
      Wait-Logged $j
      Copy-Item -Force (Join-Path $Root 'target\release\DeskFolderNotes.exe') $exe
      Write-Output "$v.exe: $([math]::Round((Get-Item $exe).Length / 1MB, 2)) MB"
    }
    & $build 'new'
    if (-not (Test-Path (Join-Path $Root 'old.exe'))) {
      if (-not (Test-Path $old)) {
        cmd /c "git -C `"$new`" worktree add --quiet --detach `"$old`" $oldCommit 2>&1"
        if ($LASTEXITCODE -ne 0) { throw 'the old version could not be fetched' }
      }
      & $build 'old'
    }
    $jobs | ForEach-Object { Wait-Logged $_ }
  }

  'test' {
    (Get-Process -Id $PID).PriorityClass = 'BelowNormal'
    $env:CARGO_TARGET_DIR = Join-Path $Root 'target'
    $j = Start-Logged 'cargo-test' (Join-Path $Root 'new\src-tauri') 'cargo test'
    $j.Process.WaitForExit()
    Get-Content -LiteralPath $j.Log | Select-String -Pattern 'test result|FAILED|panicked|^error|failed' | ForEach-Object { $_.Line }
    Write-Output "cargo test: exit code $($j.Process.ExitCode)"
    if ($j.Process.ExitCode -ne 0) { Get-Content -LiteralPath $j.Log -Tail 60; exit 1 }
  }

  { $_ -in 'old', 'new' } {
    $before = @(Get-Entries)
    $more = @()
    if ($Short -or $Step -eq 'old') { $more = @('short') }
    & $checker run $Step (Join-Path $Root "$Step.exe") "$id$Step" $Root $Out @more
    $code = $LASTEXITCODE
    Compare-Entries $before
    Write-Output "exit code $code"
  }

  'hands' {
    $before = @(Get-Entries)
    & $checker run hands (Join-Path $Root 'new.exe') "${id}new" $Root $Out hands
    $code = $LASTEXITCODE
    Compare-Entries $before
    Write-Output "exit code $code"
  }

  'menu' {
    $dev = (Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' -ErrorAction SilentlyContinue).AllowDevelopmentWithoutDevLicense
    if ($dev -ne 1) {
      Write-Output 'Developer Mode is off on this PC: a test package cannot be installed. Nothing was done.'
      exit 3
    }
    $before = @(Get-Entries)
    $new = Join-Path $Root 'new'
    # The test package gets its own name, program alias and notes. Its menu component is built
    # from the same source, and then looks for the test copy instead of the installed program.
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    function Edit-Text([string]$File, [string[]]$Pairs) {
      $t = [IO.File]::ReadAllText($File)
      for ($i = 0; $i -lt $Pairs.Count; $i += 2) {
        if (-not $t.Contains($Pairs[$i])) { throw "not found in ${File}: $($Pairs[$i])" }
        $t = $t.Replace($Pairs[$i], $Pairs[$i + 1])
      }
      [IO.File]::WriteAllText($File, $t, $utf8)
    }
    git -C $new checkout --quiet -- .
    Edit-Text (Join-Path $new 'src-tauri\src\package.rs') @(
      'RELEASE_ID: &str = "com.vidyasagaracademy.desk-folder-notes"', "RELEASE_ID: &str = `"${id}new`"",
      'EXE_NAME: &str = "DeskFolderNotes.exe"', 'EXE_NAME: &str = "DeskFolderNotesCheck.exe"')
    # Its entry has another name than the installed program's, which can be in the same menu.
    Edit-Text (Join-Path $new 'shellext\src\lib.rs') @('w!("New Desk && Folder Note")', 'w!("New Check Note")')
    Edit-Text (Join-Path $new 'msix\AppxManifest.xml') @(
      'Name="VidyasagarAcademy.DeskFolderNotes"', "Name=`"$testPackage`"",
      'Alias="DeskFolderNotes.exe"', 'Alias="DeskFolderNotesCheck.exe"')
    # build-msix.bat itself is checked as well, up to the last step: the package is not made.
    $bat = [IO.File]::ReadAllText((Join-Path $new 'build-msix.bat'))
    $bat = $bat.Replace('"!MAKEAPPX!" pack /d "msix\stage" /p "!OUT!" /o', 'echo PACKING LEFT OUT').Replace('rmdir /s /q "msix\stage"' + "`r`n" + 'echo.', 'echo.')
    [IO.File]::WriteAllText((Join-Path $new 'build-msix-check.bat'), $bat, $utf8)
    New-Item -ItemType Directory -Force (Join-Path $new 'src-tauri\target\release') | Out-Null
    Copy-Item -Force (Join-Path $Root 'new.exe') (Join-Path $new 'src-tauri\target\release\DeskFolderNotes.exe')
    $j = Start-Logged 'build-msix' $new 'call .\build-msix-check.bat < nul'
    Wait-Logged $j
    Get-Content -LiteralPath $j.Log | Select-String 'PACKING|Done|warning|error' | ForEach-Object { $_.Line }
    $stage = Join-Path $new 'msix\stage'
    Copy-Item -Force (Join-Path $Root 'new.exe') (Join-Path $stage 'DeskFolderNotesCheck.exe')
    Copy-Item -Force (Join-Path $stage 'AppxManifest.xml') (Join-Path $Out 'stage-AppxManifest.xml')
    Get-ChildItem -Recurse $stage | ForEach-Object { $_.FullName.Substring($stage.Length) } | Out-File (Join-Path $Out 'stage-files.txt')

    $own = Join-Path $env:APPDATA "${id}new"
    if (Test-Path $own) { Remove-Item -Recurse -Force $own }
    try {
      Add-AppxPackage -Register (Join-Path $stage 'AppxManifest.xml')
      $package = Get-AppxPackage -Name $testPackage
      Write-Output "test package installed: $($package.PackageFullName)"
      $data = Join-Path $env:LOCALAPPDATA "Packages\$($package.PackageFamilyName)\LocalCache\Roaming\${id}new"
      New-Item -ItemType Directory -Force $data | Out-Null
      Set-Content -LiteralPath (Join-Path $data 'settings.json') -Encoding ascii -Value '{"contextMenuEnabled":true,"autostartEnabled":false,"firstRunDone":true,"backupEnabled":false}'
      Set-Content -LiteralPath (Join-Path $data 'notes.json') -Encoding ascii -Value '{"version":1,"notes":[]}'
      & $checker menu $stage $data $Root $Out
      Write-Output "exit code $LASTEXITCODE"
    } finally {
      Get-Process -Name 'DeskFolderNotes', 'DeskFolderNotesCheck' -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($stage, [StringComparison]::OrdinalIgnoreCase) } |
        Stop-Process -Force
      Start-Sleep -Milliseconds 500
      Get-AppxPackage -Name $testPackage | Remove-AppxPackage
      if (Get-AppxPackage -Name $testPackage) { Write-Output 'WARNING: the test package is still there' } else { Write-Output 'test package removed' }
      git -C $new checkout --quiet -- .
    }
    Compare-Entries $before
  }

  'clean' {
    Get-Process -Name 'DeskFolderNotes', 'DeskFolderNotesCheck', 'new', 'old' -ErrorAction SilentlyContinue |
      Where-Object { $_.Path -and $_.Path.StartsWith($Root, [StringComparison]::OrdinalIgnoreCase) } |
      Stop-Process -Force
    Get-AppxPackage -Name $testPackage | Remove-AppxPackage
    Start-Sleep -Seconds 1
    foreach ($base in $env:APPDATA, $env:LOCALAPPDATA) {
      foreach ($v in 'new', 'old') {
        $d = Join-Path $base "$id$v"
        if (Test-Path $d) { Remove-Item -Recurse -Force $d; Write-Output "removed $d" }
      }
    }
    Write-Output "Now remove $Root (this script is inside it) and the results folder $Out."
  }
}
