# Puts the mpv that goes with the app into a folder: the unchanged build of
# the mpv project, checked against the hash below.
#   installer\get-mpv.ps1 -To target\mpv
# For another version, change all three values and mpv-sources.sh.
param([Parameter(Mandatory)][string]$To)
$ErrorActionPreference = 'Stop'

$version = '0.42.0'
$file = "mpv-v$version-x86_64-pc-windows-msvc.zip"
$sha256 = '8dd69cbab079086765fa5d873c09513b2834b85d146c1301718a757e8c0595ef'

$zip = Join-Path ([IO.Path]::GetTempPath()) $file
if (-not (Test-Path $zip) -or (Get-FileHash $zip).Hash -ne $sha256) {
    curl.exe --fail --silent --show-error --location --retry 3 --output $zip `
        "https://github.com/mpv-player/mpv/releases/download/v$version/$file"
    if ($LASTEXITCODE) { throw "Could not download $file" }
}
if ((Get-FileHash $zip).Hash -ne $sha256) { throw "$file is not the expected file" }
Expand-Archive $zip $To -Force
"mpv $version is in $To"
