# Builds and tests on this computer what GitHub does after every push:
#   .\check.ps1
# It opens a small video window for a moment, and does not touch an installed
# BeaverTV or its settings. The first run downloads the mpv of the installer.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$failed = @()

function Step($name, [scriptblock]$command) {
    "`n=== $name"
    & $command
    if ($LASTEXITCODE) { $script:failed += $name }
}

Step 'Build' { cargo build --workspace --locked }
Step 'Tests' { cargo test --workspace --locked --no-fail-fast }

# The player tests, with the mpv that goes into the installer.
& installer\get-mpv.ps1 -To target\mpv
$before = $env:TV_PLAYER_MPV
$env:TV_PLAYER_MPV = "$PSScriptRoot\target\mpv\mpv.exe"
try {
    Step 'Player tests' { cargo test --locked -p tv-player -- --ignored }
    Step 'Stress tests' { cargo test --locked -p tv-app stress -- --ignored }
} finally {
    $env:TV_PLAYER_MPV = $before
}

# The same Clippy and cargo audit as on GitHub. cargo audit goes into target,
# and only the first run has to build it.
Step 'Clippy' { cargo clippy --workspace --all-targets --locked -- -D warnings }
Step 'Get cargo audit' { cargo install cargo-audit --version 0.23.0 --locked --root target\tools }
Step 'Known security holes' { & target\tools\bin\cargo-audit.exe audit }

''
if ($failed) {
    "FAILED: $($failed -join ', ')"
    exit 1
}
'Everything passed.'
