# Updates TV kliens 0.2.0 to what build.ps1 made, looks at it, starts it and
# removes it again. Only for a computer without either app, such as GitHub's.
# It downloads 0.2.0 with gh, which needs GH_TOKEN and GITHUB_REPOSITORY.
$ErrorActionPreference = 'Stop'
$setup = Get-Item "$PSScriptRoot\..\target\installer\*-setup.exe" | Select-Object -First 1
$app = "$env:LOCALAPPDATA\Programs\BeaverTV"
$old = "$env:LOCALAPPDATA\Programs\TV kliens"
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"
$desktop = [Environment]::GetFolderPath('Desktop')
foreach ($place in $app, $old, "$uninstall\BeaverTV", "$uninstall\TV kliens") {
    if (Test-Path $place) { throw "Already installed: $place" }
}
# A computer that had the app may still have sign-ins.
foreach ($folder in 'cattube', 'tv-kliens', 'BeaverTV') {
    if (Test-Path "$env:APPDATA\$folder") { throw "There are settings in $env:APPDATA\$folder" }
}

function Check($what, $good) {
    if (-not $good) { throw "Not right: $what" }
    "ok: $what"
}

function Install($what, $file) {
    $done = Start-Process $file /S -Wait -PassThru
    Check $what ($done.ExitCode -eq 0)
}

function StartsWithWindows($name) {
    $null -ne (Get-ItemProperty $run -ErrorAction SilentlyContinue).$name
}

# Someone with 0.2.0, who starts it with Windows and has no desktop icon.
$download = "$PSScriptRoot\..\target\old-setup"
gh release download v0.2.0 --repo $env:GITHUB_REPOSITORY --pattern '*-setup.exe' --dir $download --clobber
if ($LASTEXITCODE) { throw 'Could not download 0.2.0' }
Install 'install 0.2.0' (Get-Item "$download\*-setup.exe").FullName
Check '0.2.0 is there' (Test-Path "$old\tv-kliens.exe")
if (-not (Test-Path $run)) { New-Item $run | Out-Null }
Set-ItemProperty $run 'TV kliens' "`"$old\tv-kliens.exe`""
Remove-Item "$desktop\TV kliens.lnk"
New-Item "$env:APPDATA\tv-kliens", "$env:APPDATA\cattube" -ItemType Directory | Out-Null
Set-Content "$env:APPDATA\tv-kliens\moonlight.conf" 'height = 720'
Set-Content "$env:APPDATA\cattube\installer-test.txt" 'stays'

foreach ($time in 'update from 0.2.0', 'update') {
    Install $time $setup.FullName
    Check 'the choices stay' ((StartsWithWindows 'BeaverTV') -and -not (Test-Path "$desktop\BeaverTV.lnk"))
}
Check 'the old app is gone' (-not (Test-Path $old) -and -not (Test-Path "$uninstall\TV kliens") -and
    -not (Test-Path "$menu\TV kliens.lnk") -and -not (StartsWithWindows 'TV kliens'))
foreach ($file in 'BeaverTV.exe', 'uninstall.exe', 'mpv\mpv.exe', 'mpv\msvcp140.dll', 'licenses\mpv.txt') {
    Check $file (Test-Path "$app\$file")
}
Check 'Start menu' (Test-Path "$menu\BeaverTV.lnk")

$mpv = & "$app\mpv\mpv.com" --no-config --version | Select-Object -First 1
Check "mpv starts ($mpv)" ($mpv -match '^mpv v?0\.')

# Every library has to come from Windows or from the installer.
$studio = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -property installationPath
$dumpbin = Get-ChildItem "$studio\VC\Tools\MSVC\*\bin\Hostx64\x64\dumpbin.exe" | Select-Object -Last 1
foreach ($exe in 'BeaverTV.exe', 'mpv\mpv.exe') {
    $folder = Split-Path "$app\$exe"
    $runtime = & $dumpbin /dependents "$app\$exe" | Select-String '^\s+((msvcp|vcruntime|concrt)\S+\.dll)' |
        ForEach-Object { $_.Matches[0].Groups[1].Value }
    foreach ($dll in $runtime) { Check "$exe has $dll" (Test-Path "$folder\$dll") }
}

# Windows draws by itself where there is no graphics card. There is no Vulkan
# then, so the app starts again with DirectX 12, as a new process.
Start-Process "$app\BeaverTV.exe"
Start-Sleep 15
$running = @(Get-Process BeaverTV -ErrorAction SilentlyContinue)
$log = Get-Content "$env:LOCALAPPDATA\BeaverTV\logs\beavertv.log" -ErrorAction SilentlyContinue
$log
Check 'the app writes its log' ($log)
Check 'the window opens' ($running.Count -eq 1 -and ($log -match 'draws the app') -and
    -not ($log -match '\(glow\)|did not open|could not start again|does not start again|panic'))
Check 'the settings moved' ((Get-Content "$env:APPDATA\BeaverTV\moonlight.conf") -eq 'height = 720' -and
    -not (Test-Path "$env:APPDATA\tv-kliens"))
Check 'the YouTube files stay' ((Get-Content "$env:APPDATA\cattube\installer-test.txt") -eq 'stays')
Check 'both players wait' (@(Get-Process mpv -ErrorAction SilentlyContinue).Count -eq 2)
Stop-Process $running
Start-Sleep 2
Check 'the players end with the app' (-not (Get-Process mpv -ErrorAction SilentlyContinue))

$local = $env:LOCALAPPDATA
foreach ($file in 'catfyn\cache\images\a.png', 'cattube\cache\images\a.jpg', 'cattube\data\yt-dlp\yt-dlp.exe', 'cattube\data\positions\a') {
    New-Item "$local\$file" -ItemType File -Force | Out-Null
}
Start-Process "$app\uninstall.exe" /S -Wait
for ($i = 0; $i -lt 20 -and (Test-Path $app); $i++) { Start-Sleep 1 }
Check 'uninstall' (-not (Test-Path $app) -and -not (StartsWithWindows 'BeaverTV'))
Check 'the settings are still there' (Test-Path "$env:APPDATA\BeaverTV\moonlight.conf")
Check 'the downloads are gone' (-not (Test-Path "$local\catfyn\cache") -and -not (Test-Path "$local\cattube\cache") -and
    -not (Test-Path "$local\BeaverTV\cache") -and -not (Test-Path "$local\cattube\data\yt-dlp"))
Check 'the places in videos stay' (Test-Path "$local\cattube\data\positions\a")
