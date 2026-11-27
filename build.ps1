# Build the NoteSheet WebAssembly engine and its JS bindings.
param([string]$OutDir = "pkg")

$ErrorActionPreference = "Stop"

$Crate = "notesheet"
$Target = "wasm32-unknown-unknown"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
  Write-Error "cargo not found - install Rust from https://rustup.rs"
}

$installed = & rustup target list --installed 2>$null
if ($installed -notcontains $Target) {
  Write-Host "Adding $Target target..."
  & rustup target add $Target
}

if (-not (Get-Command wasm-bindgen -ErrorAction SilentlyContinue)) {
  Write-Error "wasm-bindgen CLI not found. Install with: cargo install wasm-bindgen-cli --version 0.2.100"
}

Write-Host "Building $Crate for $Target (release, render feature)..."
& cargo build --target $Target --release --features render
if ($LASTEXITCODE -ne 0) { Write-Error "cargo build failed" }

Write-Host "Generating bindings into $OutDir..."
& wasm-bindgen `
  --target web `
  --out-dir $OutDir `
  --out-name $Crate `
  --no-typescript `
  "target/$Target/release/$Crate.wasm"
if ($LASTEXITCODE -ne 0) { Write-Error "wasm-bindgen failed" }

Write-Host ""
Write-Host "Done."
Get-ChildItem $OutDir | Select-Object Name, Length
Write-Host ""
Write-Host "Serve the site with:  python -m http.server 8080"
