#!/bin/bash
# Builds Layers signed with its own certificate. macOS then sees every version as the same app, and
# keeps the folder access it was given. Arguments go to "tauri build".
# The certificate comes from LAYERS_CERTIFICATE (base64) or ~/.tauri/layers-signing.p12.
set -euo pipefail
cd "$(dirname "$0")/.."

# The certificate every version so far is signed with. Another one makes macOS ask again.
identity=3E3216ECB3A246629784A439A54741C3EA906B72

work=$(mktemp -d)
keychain=$work/signing.keychain-db
before=()
while IFS= read -r line; do before+=("$(sed 's/^ *"//;s/"$//' <<<"$line")"); done < <(security list-keychains -d user)
cleanup() {
  security list-keychains -d user -s "${before[@]}"
  security delete-keychain "$keychain" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

certificate=$HOME/.tauri/layers-signing.p12
if [ -n "${LAYERS_CERTIFICATE:-}" ]; then
  certificate=$work/signing.p12
  (umask 077; base64 -d <<<"$LAYERS_CERTIFICATE" > "$certificate")
  unset LAYERS_CERTIFICATE
fi
password=$(uuidgen)
security create-keychain -p "$password" "$keychain"
security set-keychain-settings "$keychain"
security unlock-keychain -p "$password" "$keychain"
# The file is what has to stay secret; its password is only there because the format wants one.
security import "$certificate" -k "$keychain" -P layers -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain" "${before[@]}"

APPLE_SIGNING_IDENTITY=$identity npx tauri build "$@"

target=src-tauri/target
for argument in "$@"; do case $argument in *-apple-darwin) target=$target/$argument ;; esac; done
app=$target/release/bundle/macos/Layers.app
codesign --verify --deep --strict "$app"
if ! codesign -d -r- "$app" 2>/dev/null | grep -qi "identifier \"dev.sheaf.app\" and certificate leaf = H\"$identity\""; then
  echo "Layers is not signed with its own certificate." >&2
  exit 1
fi
echo "Signed: $app"
