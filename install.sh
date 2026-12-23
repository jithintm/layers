#!/bin/sh
# Installs the latest Layers, or updates the copy you have:
#   curl -fsSL https://raw.githubusercontent.com/jithintm/layers/main/install.sh | sh
# Set LAYERS_DIR to install somewhere other than Applications.
set -eu

fail() { echo "Layers was not installed: $1" >&2; exit 1; }

cleanup() {
  # If the swap was cut short, the copy that was there goes back.
  if [ -n "$stage" ] && [ -d "$stage/old.app" ] && [ ! -e "$app" ]; then mv "$stage/old.app" "$app"; fi
  if [ -n "$stage" ]; then rm -rf "$stage"; fi
}

# In a function, so a download of this script that stops halfway runs nothing.
main() {
  [ "$(uname -s)" = Darwin ] || fail "it only runs on macOS."
  [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 12 ] || fail "it needs macOS 12 or later."

  dir=${LAYERS_DIR:-/Applications}
  if [ -z "${LAYERS_DIR:-}" ] && [ ! -w "$dir" ]; then dir=$HOME/Applications; fi
  mkdir -p "$dir" || fail "$dir could not be created."
  app=$dir/Layers.app
  stage=
  trap cleanup EXIT
  trap 'exit 1' HUP INT TERM
  # Next to the app, so the swap at the end is instant.
  stage=$(mktemp -d "$dir/.layers-install.XXXXXX") || fail "$dir can't be written to."

  echo "Downloading the latest Layers..."
  curl -fL --proto '=https' --retry 3 --progress-bar -o "$stage/layers.zip" \
    https://github.com/jithintm/layers/releases/latest/download/Layers-macos-universal.zip || fail "the download did not work."
  ditto -x -k "$stage/layers.zip" "$stage/new" || fail "the download is damaged."
  codesign --verify --deep --strict "$stage/new/Layers.app" || fail "the download is damaged."
  version=$(plutil -extract CFBundleShortVersionString raw "$stage/new/Layers.app/Contents/Info.plist")

  if [ -e "$app" ]; then mv "$app" "$stage/old.app"; fi
  mv "$stage/new/Layers.app" "$app" || fail "it could not be moved to $dir."

  echo "Layers $version is in $dir."
  if pgrep -xq layers; then echo "Layers is open: click Restart in it to use this version."; else echo "Open it with: open \"$app\""; fi
}

main
