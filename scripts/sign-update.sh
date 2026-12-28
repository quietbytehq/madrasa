#!/usr/bin/env bash
# Sign update packages with the project's key (ADR 0015, docs/RELEASING.md).
#
#   scripts/sign-update.sh <version> <file>...
#
# Writes <file>.sig beside each file. <version> is the number alone (0.6.3): it goes into
# the part of the signature that the signature itself covers, and every install refuses a
# package whose signed version is not the one its manifest announces.
#
# The key comes from the environment only, never from an argument or a file in the
# repository:
#   TAURI_SIGNING_PRIVATE_KEY            the private key, as `tauri signer generate` wrote it
#   TAURI_SIGNING_PRIVATE_KEY_PASSWORD   its password
# Needs `pnpm install` done: the Tauri CLI does the signing, the same one that builds.
set -euo pipefail
if [ $# -lt 2 ]; then
  echo "usage: scripts/sign-update.sh <version> <file>..." >&2
  exit 2
fi
version="$1"
shift
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "The version must be the number alone, like 0.6.3 (got: $version)." >&2
  exit 2
fi
if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  echo "TAURI_SIGNING_PRIVATE_KEY is not set: nothing to sign with." >&2
  exit 1
fi
# An unset password and an empty one are the same to the signer; without the variable it
# would stop and ask.
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"
root="$(cd "$(dirname "$0")/.." && pwd)"
for file in "$@"; do
  if [ ! -f "$file" ]; then
    echo "No such file: $file" >&2
    exit 1
  fi
  dir="$(cd "$(dirname "$file")" && pwd)"
  path="$dir/$(basename "$file")"
  rm -f "$path.sig"
  # Under Git Bash on Windows the signer is a Windows program and wants a Windows path.
  native="$path"
  if command -v cygpath > /dev/null 2>&1; then
    native="$(cygpath -w "$path")"
  fi
  # The signer prints the signature (public) and never the key; its output is kept out of
  # the log all the same.
  if ! (cd "$root/apps/desktop" && pnpm exec tauri signer sign --app-version "$version" "$native" > /dev/null); then
    echo "Could not sign $(basename "$file")." >&2
    exit 1
  fi
  if [ ! -s "$path.sig" ]; then
    echo "The signer wrote no signature for $(basename "$file")." >&2
    exit 1
  fi
  echo "signed $(basename "$file") as version $version"
done
