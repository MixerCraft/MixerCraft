# Builds MixerCraft and assembles a ready-to-run folder: dist\MixerCraft\
# Run from the repository root:  powershell -ExecutionPolicy Bypass -File scripts\package.ps1
$ErrorActionPreference = "Stop"

# Link the C runtime into the program, so it runs without the Visual C++ Redistributable.
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --release --locked -p MixerCraft
if ($LASTEXITCODE -ne 0) { throw "The build failed." }

$dist = "dist\MixerCraft"
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force $dist | Out-Null

Copy-Item "target\release\MixerCraft.exe" $dist
Copy-Item -Recurse "assets\Node" "$dist\Node"
# Only what MixerCraft needs to run. Profiles and plugins come from the store; the guides, licence
# and changelog are online.
Write-Host "Done: $dist"
