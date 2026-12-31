<#
.SYNOPSIS
    Build TinyASR SDK (DLL), CLI (.exe), and all runnable Windows demo executables into ./dist/
#>
$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

Write-Host "==> 1/5 Building tinyasr_sdk.dll & tinyasr-stt.exe (Rust release)..." -ForegroundColor Cyan
cargo build --manifest-path rust/Cargo.toml -p tinyasr-sdk -p tinyasr-windows-cli --release

New-Item -ItemType Directory -Force -Path dist/sdk | Out-Null
Copy-Item rust/target/release/tinyasr_sdk.dll dist/sdk/
Copy-Item rust/target/release/tinyasr_sdk.dll.lib dist/sdk/
Copy-Item rust/target/release/tinyasr-stt.exe dist/sdk/
Copy-Item rust/tinyasr-sdk/include/tinyasr_sdk.h dist/sdk/

if (Get-Command dotnet -ErrorAction SilentlyContinue) {
    Write-Host "==> 2/5 Building C# WinForms Demo (TinyAsrDemo.exe)..." -ForegroundColor Cyan
    dotnet publish sdk-demos/csharp/TinyAsrDemo.csproj -c Release -r win-x64 --self-contained false -p:PublishSingleFile=true -o dist/csharp-desktop
    Copy-Item rust/target/release/tinyasr_sdk.dll dist/csharp-desktop/
} else {
    Write-Warning "dotnet not found, skipping C# WinForms build."
}

if (Get-Command python -ErrorAction SilentlyContinue) {
    Write-Host "==> 3/5 Building Python Web UI & Desktop Tkinter Demos (.exe)..." -ForegroundColor Cyan
    python -m pip install --quiet pyinstaller sounddevice
    pyinstaller --onefile --clean --name tinyasr-python-web --add-data "sdk-demos/web-ui/index.html;web-ui" --distpath dist/python-web sdk-demos/python/demo.py
    Copy-Item rust/target/release/tinyasr_sdk.dll dist/python-web/
    pyinstaller --onefile --windowed --clean --name tinyasr-python-desktop --collect-binaries sounddevice --distpath dist/python-desktop sdk-demos/python/desktop_demo.py
    Copy-Item rust/target/release/tinyasr_sdk.dll dist/python-desktop/
} else {
    Write-Warning "python not found, skipping Python .exe builds."
}

if (Get-Command npm -ErrorAction SilentlyContinue) {
    Write-Host "==> 4/5 Packaging Node.js Web UI Demo..." -ForegroundColor Cyan
    New-Item -ItemType Directory -Force -Path dist/nodejs-web/web-ui | Out-Null
    Copy-Item sdk-demos/nodejs/demo.mjs dist/nodejs-web/
    Copy-Item sdk-demos/nodejs/package.json dist/nodejs-web/
    Copy-Item sdk-demos/web-ui/index.html dist/nodejs-web/web-ui/
    Copy-Item rust/target/release/tinyasr_sdk.dll dist/nodejs-web/
    npm --prefix dist/nodejs-web install --omit=dev
    Set-Content -Path dist/nodejs-web/start-demo.bat -Value "@echo off`r`ncd /d `"%~dp0`"`r`nnode demo.mjs %*`r`npause"
} else {
    Write-Warning "npm not found, skipping Node.js package."
}

Write-Host "==> 5/5 Done! All executables are in: $Root\dist" -ForegroundColor Green
