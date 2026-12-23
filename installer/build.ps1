# Builds the installer: target\installer\TV-kliens-<version>-setup.exe
# It needs Rust, Python, NSIS (makensis) and Visual Studio's C++ tools.
param([string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root

function Run([scriptblock]$command) {
    & $command
    if ($LASTEXITCODE) { throw "Failed: $command" }
}

if (-not $Version) {
    $Version = [regex]::Match((Get-Content crates/tv-app/Cargo.toml -Raw), '(?m)^version = "(.+)"').Groups[1].Value
}
$out = "$root\target\installer"
$files = "$out\files"
if (Test-Path $files) { Remove-Item $files -Recurse }
New-Item $files -ItemType Directory -Force | Out-Null

# The C++ runtime goes into the program, because a new Windows has none.
$before = $env:RUSTFLAGS
$env:RUSTFLAGS = '-C target-feature=+crt-static'
Run { cargo build --release --locked -p tv-app --target x86_64-pc-windows-msvc }
$env:RUSTFLAGS = $before
Copy-Item target\x86_64-pc-windows-msvc\release\tv-kliens.exe, installer\tv-kliens.ico $files

# mpv needs the runtime beside it.
& "$PSScriptRoot\get-mpv.ps1" -To "$files\mpv"
Remove-Item "$files\mpv\*.bat"
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$studio = & $vswhere -latest -products * -property installationPath
$runtime = Get-ChildItem "$studio\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory | Select-Object -Last 1
if (-not $runtime) { throw 'The C++ runtime is not in Visual Studio' }
Copy-Item "$runtime\msvcp140.dll", "$runtime\vcruntime140.dll", "$runtime\vcruntime140_1.dll" "$files\mpv"

Run { python installer/licenses.py "$files\licenses" }

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) { $makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
$setup = "$out\TV-kliens-$Version-setup.exe"
Run { & $makensis -V2 "-DVERSION=$Version" "-DFILES=$files" "-DOUT=$setup" installer\tv-kliens.nsi }
"$setup ($([math]::Round((Get-Item $setup).Length / 1MB)) MB)"
