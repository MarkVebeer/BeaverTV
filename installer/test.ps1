# Installs what build.ps1 made, looks at it, starts it and removes it again.
# Only for a computer without TV kliens, such as GitHub's.
$ErrorActionPreference = 'Stop'
$setup = Get-Item "$PSScriptRoot\..\target\installer\*-setup.exe" | Select-Object -First 1
$app = "$env:LOCALAPPDATA\Programs\TV kliens"
if (Test-Path $app) { throw "TV kliens is already installed" }

function Check($what, $good) {
    if (-not $good) { throw "Not right: $what" }
    "ok: $what"
}

foreach ($time in 'install', 'update') {
    $done = Start-Process $setup /S -Wait -PassThru
    Check $time ($done.ExitCode -eq 0)
}
foreach ($file in 'tv-kliens.exe', 'uninstall.exe', 'mpv\mpv.exe', 'mpv\msvcp140.dll', 'licenses\mpv.txt') {
    Check $file (Test-Path "$app\$file")
}
Check 'Start menu' (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\TV kliens.lnk")

$mpv = & "$app\mpv\mpv.com" --no-config --version | Select-Object -First 1
Check "mpv starts ($mpv)" ($mpv -match '^mpv v?0\.')

# Every library has to come from Windows or from the installer.
$studio = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$dumpbin = Get-ChildItem "$studio\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1
foreach ($exe in 'tv-kliens.exe', 'mpv\mpv.exe') {
    $folder = Split-Path "$app\$exe"
    $runtime = & $dumpbin /dependents "$app\$exe" | Select-String '^\s+((msvcp|vcruntime|concrt)\S+\.dll)' |
        ForEach-Object { $_.Matches[0].Groups[1].Value }
    foreach ($dll in $runtime) { Check "$exe has $dll" (Test-Path "$folder\$dll") }
}

# Windows draws by itself where there is no graphics card.
$running = Start-Process "$app\tv-kliens.exe" -PassThru
Start-Sleep 15
$log = Get-Content "$env:LOCALAPPDATA\tv-kliens\logs\tv-kliens.log" -ErrorAction SilentlyContinue
$log
Check 'the app writes its log' ($log)
Check 'the window opens' (-not $running.HasExited -and -not ($log -match 'wgpu failed|did not open|panicked'))
Check 'both players wait' (@(Get-Process mpv -ErrorAction SilentlyContinue).Count -eq 2)
Stop-Process $running
Start-Sleep 2
Check 'the players end with the app' (-not (Get-Process mpv -ErrorAction SilentlyContinue))

Start-Process "$app\uninstall.exe" /S -Wait
for ($i = 0; $i -lt 20 -and (Test-Path $app); $i++) { Start-Sleep 1 }
Check 'uninstall' (-not (Test-Path $app))
