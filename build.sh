#!/usr/bin/env bash
# Build the NoteSheet WebAssembly engine and its JS bindings.
set -euo pipefail

CRATE="notesheet"
TARGET="wasm32-unknown-unknown"
OUT_DIR="${1:-pkg}"

command -v cargo >/dev/null || { echo "cargo not found - install Rust from https://rustup.rs"; exit 1; }

if ! rustup target list --installed | grep -q "$TARGET"; then
  echo "Adding $TARGET target..."
  rustup target add "$TARGET"
fi

if ! command -v wasm-bindgen >/dev/null; then
  echo "wasm-bindgen CLI not found."
  echo "Install it with:  cargo install wasm-bindgen-cli --version 0.2.100"
  exit 1
fi

echo "Building $CRATE for $TARGET (release, render feature)..."
cargo build --target "$TARGET" --release --features render

echo "Generating bindings into $OUT_DIR..."
wasm-bindgen \
  --target web \
  --out-dir "$OUT_DIR" \
  --out-name "$CRATE" \
  --no-typescript \
  "target/$TARGET/release/$CRATE.wasm"

echo
echo "Done."
ls -lh "$OUT_DIR"
echo
echo "Serve the site with:  python3 -m http.server 8080"
