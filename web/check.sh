#!/bin/sh
# Checks that the website in target/site starts. Usage: web/check.sh <chrome command>
set -eu
cd "$(dirname "$0")/.."

python3 -m http.server --directory target/site --bind 127.0.0.1 8765 2>/dev/null &
server=$!
profile=$(mktemp -d)
trap 'kill $server; rm -rf "$profile"' EXIT
sleep 1

page=$(timeout 60 "$1" --headless --no-sandbox --enable-unsafe-swiftshader --user-data-dir="$profile" \
  --virtual-time-budget=20000 --dump-dom http://127.0.0.1:8765/ 2>/dev/null)
# The page hides its message once the window is open.
if ! echo "$page" | grep -q '<div id="message" hidden'; then
  echo "The window did not open:"
  echo "$page" | grep 'id="message"'
  exit 1
fi
echo "The page starts."
