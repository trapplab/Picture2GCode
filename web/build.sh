#!/bin/sh
# Builds the website into target/site. Needs the Rust target wasm32-unknown-unknown and the
# wasm-bindgen command in the version from Cargo.lock.
set -eu
cd "$(dirname "$0")/.."

# The folder is named after the version, so browsers never mix cached files of two releases.
version=v$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml)
site=target/site

# wasm-bindgen reads sections that `strip` would remove, so it removes the names itself.
CARGO_PROFILE_RELEASE_STRIP=false \
  cargo rustc --locked --release --lib --crate-type cdylib --target wasm32-unknown-unknown
rm -rf "$site"
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir "$site/$version" \
  target/wasm32-unknown-unknown/release/picture2gcode.wasm
cp web/worker.js "$site/$version/"
sed "s/VERSION/$version/g" web/index.html >"$site/index.html"
# Tells GitHub Pages to publish the files as they are.
touch "$site/.nojekyll"
