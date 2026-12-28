#!/usr/bin/env bash
# The key that signs Madrasa's update packages, checked before anything is built
# (ADR 0015, docs/RELEASING.md).
#
# The public half is committed in apps/desktop/src-tauri/tauri.conf.json
# (plugins.updater.pubkey) and built into every install. The private half and its password
# reach this script only through the environment, from two GitHub secrets:
#   TAURI_SIGNING_PRIVATE_KEY            the private key, as `tauri signer generate` wrote it
#   TAURI_SIGNING_PRIVATE_KEY_PASSWORD   its password
# Nothing of either is printed.
#
# Prints one line, `signing=on` or `signing=off`, and says why on stderr:
#   neither key           off  builds cannot update themselves yet
#   public key only       off  this build's packages get no signature and no manifest
#   private key only      FAILS: packages would be signed that no install can check
#   both, and they match  on
#   both, different keys  FAILS: every install would refuse every package
#
# Needs: jq, minisign (apt install minisign), and `pnpm install` done (the Tauri CLI signs).
# UPDATE_PUBLIC_KEY overrides the committed public key: CI uses it with a key made for
# the one run.
set -euo pipefail
cd "$(dirname "$0")/.."

public="${UPDATE_PUBLIC_KEY-$(jq -r '.plugins.updater.pubkey // ""' apps/desktop/src-tauri/tauri.conf.json)}"
private="${TAURI_SIGNING_PRIVATE_KEY:-}"

if [ -z "$public" ] && [ -z "$private" ]; then
  echo "No update key yet: these builds cannot update themselves (docs/RELEASING.md says how to add one)." >&2
  echo "signing=off"
  exit 0
fi
if [ -z "$private" ]; then
  echo "A public key is committed but the secret TAURI_SIGNING_PRIVATE_KEY is not set here:" >&2
  echo "this build's packages get no signature and no manifest, so no install is offered them." >&2
  echo "signing=off"
  exit 0
fi
if [ -z "$public" ]; then
  echo "The secret TAURI_SIGNING_PRIVATE_KEY is set, but tauri.conf.json has no public key" >&2
  echo "(plugins.updater.pubkey). Packages would be signed that no install can check." >&2
  echo "Commit the public key first: docs/RELEASING.md." >&2
  exit 1
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The public key is base64 of minisign's two lines; the key itself is the second.
if ! key_line=$(printf '%s' "$public" | base64 -d 2>/dev/null | sed -n 2p) || [ -z "$key_line" ]; then
  echo "plugins.updater.pubkey in tauri.conf.json is not a public key from \`tauri signer generate\`." >&2
  exit 1
fi

printf 'Madrasa update key check\n' > "$work/probe"
if ! scripts/sign-update.sh 0.0.0 "$work/probe" > "$work/sign.log" 2>&1; then
  echo "The private key could not sign: wrong password, or the secret is not the key file's text." >&2
  # The signer's own words, which never include the key or the password.
  grep -i -m3 'error\|incorrect\|wrong\|invalid' "$work/sign.log" >&2 || true
  exit 1
fi
base64 -d "$work/probe.sig" > "$work/probe.minisig"
if ! minisign -V -q -P "$key_line" -m "$work/probe" -x "$work/probe.minisig" 2> "$work/verify.log"; then
  echo "The private key in the secret is NOT the pair of the public key in tauri.conf.json." >&2
  echo "Every install would refuse every package of this release. Nothing was built." >&2
  echo "Put the right key in the secret, or (only for a deliberate change of key, which every" >&2
  echo "school then installs by hand once) commit the new public key. docs/RELEASING.md." >&2
  exit 1
fi
echo "The signing key matches the public key built into the app." >&2
echo "signing=on"
