#!/usr/bin/env bash
# Write the manifest of a release's update packages, `latest.json` (ADR 0015).
#
#   scripts/update-manifest.sh <tag> <folder> [<repository>] > latest.json
#
# <folder> holds the signatures made by scripts/sign-update.sh (anywhere below it):
# Madrasa_X.Y.Z_x64-setup.exe.sig, Madrasa_X.Y.Z_amd64.AppImage.sig,
# Madrasa_X.Y.Z_amd64.deb.sig. The manifest names each package by the kind of install it
# is for, where the release will serve it, and its signature. An install takes the entry
# of its own kind and verifies the package against the key built into it.
#
# Stops when a signature was not made for this release's version, or when no package is
# signed at all: a manifest that installs would refuse is worse than none.
set -euo pipefail
if [ $# -lt 2 ]; then
  echo "usage: scripts/update-manifest.sh <tag> <folder> [<owner/repository>]" >&2
  exit 2
fi
tag="$1"
folder="$2"
repository="${3:-quietbytehq/madrasa}"
release="${tag#v}"
version="${release%%-*}"
if ! [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "The tag must be like v0.6.3 or v0.6.3-alpha (got: $tag)." >&2
  exit 2
fi

platforms='{}'
count=0
while IFS= read -r sig; do
  file="$(basename "${sig%.sig}")"
  case "$file" in
    *-setup.exe) os=windows; kind=nsis ;;
    *.AppImage) os=linux; kind=appimage ;;
    *.deb) os=linux; kind=deb ;;
    *) continue ;;
  esac
  case "$file" in
    *_x64-setup.exe | *_amd64.AppImage | *_amd64.deb | *x86_64*) arch=x86_64 ;;
    *_arm64-setup.exe | *_aarch64.AppImage | *_arm64.deb | *aarch64*) arch=aarch64 ;;
    *)
      echo "Cannot tell which processor $file is for." >&2
      exit 1
      ;;
  esac
  signature="$(tr -d '\r\n' < "$sig")"
  # The line inside the signature that the signature covers: what it was signed as.
  signed="$(printf '%s' "$signature" | base64 -d | sed -n 's/^trusted comment: //p' | tr '\t' '\n')"
  signed_version="$(printf '%s\n' "$signed" | sed -n 's/^version://p')"
  signed_file="$(printf '%s\n' "$signed" | sed -n 's/^file://p')"
  if [ "$signed_version" != "$version" ]; then
    echo "$file was signed as version '${signed_version:-none}', not $version: sign it with scripts/sign-update.sh $version." >&2
    exit 1
  fi
  if [ "$signed_file" != "$file" ]; then
    echo "$(basename "$sig") is the signature of '$signed_file', not of $file." >&2
    exit 1
  fi
  target="$os-$arch-$kind"
  if [ "$(jq -r --arg t "$target" 'has($t)' <<< "$platforms")" = "true" ]; then
    echo "Two packages for $target under $folder." >&2
    exit 1
  fi
  platforms="$(jq --arg t "$target" --arg s "$signature" \
    --arg u "https://github.com/$repository/releases/download/$tag/$file" \
    '. + {($t): {signature: $s, url: $u}}' <<< "$platforms")"
  count=$((count + 1))
done < <(find "$folder" -type f -name '*.sig' | LC_ALL=C sort)

if [ "$count" -eq 0 ]; then
  echo "No signed package under $folder: no manifest." >&2
  exit 1
fi
jq -n --arg version "$version" --arg tag "$tag" --arg repository "$repository" \
  --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --argjson platforms "$platforms" \
  '{version: $version,
    notes: ("Madrasa " + ($tag | ltrimstr("v")) + ". What is new: https://github.com/" + $repository + "/releases/tag/" + $tag),
    pub_date: $date,
    platforms: $platforms}'
