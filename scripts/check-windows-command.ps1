# Installs the setup in target/release/bundle and checks the `nuzky` command as a new terminal finds it, in a real
# console too: the app is made for a window, so words that reach a pipe can still miss the console. Then uninstalls it
# and checks that PATH is as before.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:RUNNER_TEMP 'Nuzky'
$bin = Join-Path $dir 'bin'
$version = 'nuzky ' + (Get-Content src-tauri/tauri.conf.json -Raw | ConvertFrom-Json).version
function UserPath { (Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
function Install {
  $setup = Get-Item target/release/bundle/nsis/*-setup.exe
  $done = Start-Process $setup.FullName -ArgumentList '/S', "/D=$dir" -Wait -PassThru
  if ($done.ExitCode -ne 0) { throw "The installer ended with $($done.ExitCode)" }
}

function Uninstall { Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S', "_?=$dir" -Wait }

# The step before this one in ci.yml installed it too.
if (Test-Path (Join-Path $dir 'uninstall.exe')) { Uninstall }
$before = UserPath
if (($before -split ';') -contains $bin) { throw "The uninstaller left $bin on PATH" }
Install
if (-not (UserPath).EndsWith($bin)) { throw "The installer did not add $bin to PATH: $(UserPath)" }
if (Get-ChildItem $bin -Exclude nuzky.exe) { throw "$bin puts more than nuzky.exe on PATH" }
$env:PATH = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + (UserPath)
$found = (Get-Command nuzky).Source
if ($found -ne (Join-Path $bin 'nuzky.exe')) { throw "nuzky is $found" }

& 'C:\Program Files\Git\bin\bash.exe' scripts/check-command.sh nuzky
if ($LASTEXITCODE -ne 0) { throw 'The nuzky command does not work' }

$script = Join-Path $env:RUNNER_TEMP 'console.ps1'
$seen = Join-Path $env:RUNNER_TEMP 'console.txt'
@'
param($seen)
nuzky version
nuzky probe missing.mp4
$code = $LASTEXITCODE
$raw = $Host.UI.RawUI
$all = New-Object System.Management.Automation.Host.Rectangle 0, 0, ($raw.BufferSize.Width - 1), $raw.CursorPosition.Y
$cells = $raw.GetBufferContents($all)
$text = for ($y = 0; $y -lt $cells.GetLength(0); $y++) { -join (0..($cells.GetLength(1) - 1) | ForEach-Object { $cells[$y, $_].Character }) }
($text + "exit $code") | Set-Content $seen
'@ | Set-Content $script
Start-Process powershell -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $script, $seen -Wait
$console = Get-Content $seen -Raw
Write-Output "In a console:`n$console"
if (-not $console.Contains($version) -or -not $console.Contains('Error: ') -or -not $console.Contains('exit 1')) {
  throw 'The nuzky command says nothing in a console'
}

# What the user took out of PATH stays out after an update.
Set-ItemProperty 'HKCU:\Environment' Path $before -Type ExpandString
Install
if (UserPath | Select-String -SimpleMatch $bin) { throw 'An update added the folder to PATH again' }
& (Join-Path $dir 'nuzky-app.exe') cli command add | Out-Host
if (-not (UserPath).EndsWith($bin)) { throw 'nuzky command add did not add the folder' }

Uninstall
if ((UserPath) -ne $before) { throw "The uninstaller left PATH as $(UserPath) instead of $before" }
if (Test-Path (Join-Path $bin 'nuzky.exe')) { throw 'The uninstaller left nuzky.exe' }
