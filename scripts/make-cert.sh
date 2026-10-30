#!/bin/sh
# One-time wizard (PLAN §25.3): makes timewent's own code-signing certificate, adds it to your login
# keychain (local builds) and, if you want, to the GitHub repo's secrets (release builds).
# Free and self-signed: it gives every build the same identity, so macOS keeps the Accessibility
# grant across updates. It is not Apple notarization.
set -e
NAME="timewent self-signed"
KEEP="$HOME/.timewent-signing"
REPO="GDenizKaratas/timewent"

ask() { printf '%s [y/N] ' "$1"; read -r a; [ "$a" = y ] || [ "$a" = Y ]; }
step() { printf '\n\033[1m%s\033[0m\n' "$1"; }

step "1/3  Certificate"
if security find-certificate -c "$NAME" >/dev/null 2>&1; then
  echo "\"$NAME\" is already in your keychain. Skipping."
  [ -f "$KEEP/cert.p12" ] || echo "Note: no backup in $KEEP. The GitHub step needs the .p12 from when it was made."
else
  echo "This creates \"$NAME\" (valid 20 years) and adds it to your login keychain."
  ask "Go ahead?" || exit 0
  mkdir -p "$KEEP" && chmod 700 "$KEEP"
  TMP="$(mktemp -d)"
  trap 'rm -rf "$TMP"' EXIT
  cat > "$TMP/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
  openssl req -x509 -newkey rsa:2048 -nodes -keyout "$TMP/key.pem" -out "$TMP/cert.pem" -days 7300 -config "$TMP/cert.cnf" 2>/dev/null
  PW="$(openssl rand -hex 16)"
  LEGACY=""
  openssl version | grep -q '^OpenSSL 3' && LEGACY="-legacy" # macOS's keychain reads only the older p12 format
  openssl pkcs12 -export $LEGACY -inkey "$TMP/key.pem" -in "$TMP/cert.pem" -name "$NAME" -out "$KEEP/cert.p12" -passout "pass:$PW"
  printf '%s' "$PW" > "$KEEP/password"
  chmod 600 "$KEEP/cert.p12" "$KEEP/password"
  security import "$KEEP/cert.p12" -P "$PW" -T /usr/bin/codesign >/dev/null
  echo "✓ added to your login keychain"
  echo "✓ backup in $KEEP (keep it: a new certificate means one more Accessibility reset for everyone)"
fi

step "2/3  GitHub secrets (release builds)"
if [ ! -f "$KEEP/cert.p12" ]; then
  echo "No $KEEP/cert.p12, so skipping."
elif ! command -v gh >/dev/null 2>&1; then
  echo "The gh command isn't installed. Add these by hand in GitHub → $REPO → Settings → Secrets → Actions:"
  echo "  MACOS_CERT_P12       = output of: base64 -i $KEEP/cert.p12"
  echo "  MACOS_CERT_PASSWORD  = contents of $KEEP/password"
elif ask "Set MACOS_CERT_P12 and MACOS_CERT_PASSWORD on $REPO now (uses gh)?"; then
  base64 -i "$KEEP/cert.p12" | gh secret set MACOS_CERT_P12 --repo "$REPO"
  gh secret set MACOS_CERT_PASSWORD --repo "$REPO" < "$KEEP/password"
  echo "✓ secrets set"
fi

step "3/3  First signed build"
echo "Run:  npm run build"
echo "The first time, macOS asks whether codesign may use the key. Choose \"Always Allow\"."
echo "After installing that build, turn timewent off and on once in System Settings → Privacy &"
echo "Security → Accessibility. From then on the grant stays across builds and updates."
