#!/bin/sh
# Signs timewent.app with the project's own certificate (PLAN §25.3), so every build has the same
# identity and macOS keeps the Accessibility grant across updates. Without the certificate the app
# stays ad-hoc signed (it still runs; macOS just asks for Accessibility again after each build).
#   sh scripts/sign-app.sh target/release/bundle/macos/timewent.app
# Make the certificate once with scripts/make-cert.sh. TIMEWENT_REQUIRE_SIGN=1 turns "no
# certificate" into an error (release builds).
set -e
APP="$1"
NAME="${TIMEWENT_SIGN_NAME:-timewent self-signed}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"

if [ ! -d "$APP" ]; then
  echo "timewent: no app at $APP" >&2
  exit 1
fi
HASH="$(security find-certificate -c "$NAME" -Z 2>/dev/null | awk '/SHA-1/ { print $3; exit }')"
if [ -z "$HASH" ]; then
  echo "timewent: no \"$NAME\" certificate, so the app stays ad-hoc signed."
  echo "          macOS will ask for Accessibility again after each build. Run scripts/make-cert.sh once."
  [ -z "$TIMEWENT_REQUIRE_SIGN" ] || exit 1
  exit 0
fi
codesign --force --deep --sign "$HASH" --identifier dev.timewent.app \
  --entitlements "$ROOT/src-tauri/Entitlements.plist" "$APP"
codesign --verify --deep --strict "$APP"
echo "→ signed $APP ($NAME)"
