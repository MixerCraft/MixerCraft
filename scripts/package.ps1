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
foreach ($folder in "Node", "Plugins", "Profiles") {
    Copy-Item -Recurse "assets\$folder" "$dist\$folder"
}
Copy-Item -Recurse docs "$dist\docs"
Copy-Item README.md, CHANGELOG.md $dist
if (Test-Path LICENSE) { Copy-Item LICENSE $dist }
Write-Host "Done: $dist"
