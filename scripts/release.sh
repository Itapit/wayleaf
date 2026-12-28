#!/usr/bin/env bash
# A release from Cargo.toml's version and the top part of CHANGELOG.md:
#   release.sh notes         what it will say
#   release.sh check         whether it can be made, before the long build
#   release.sh draft <zip>   make the draft; a person publishes it
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"\r\{0,1\}$/\1/p' "$root/Cargo.toml" | head -n 1)"
tag="v$version"
title="Wayleaf $(sed -n 's/^## //p' "$root/CHANGELOG.md" | head -n 1 | tr -d '\r')"
notes="$(awk '/^## /{part++; next} part==1' "$root/CHANGELOG.md" | tr -d '\r')"

case "${1:-}" in
  notes)
    printf '%s (%s)\n%s\n' "$title" "$tag" "$notes"
    ;;
  check)
    if [ "${GITHUB_REF:-}" != refs/heads/main ]; then
      echo "Releases are made from main, not ${GITHUB_REF:-here}." >&2
      exit 1
    fi
    tags="$(git -C "$root" ls-remote origin "refs/tags/$tag")"
    if [ -n "$tags" ]; then
      echo "$tag is already out. Raise the version in Cargo.toml first." >&2
      exit 1
    fi
    echo "Ready to draft $title ($tag)."
    ;;
  draft)
    zip="Wayleaf-$version-Windows.zip"
    cp "$2" "$zip"
    # A draft of the same version that nobody published gives way to this one.
    if [ "$(gh release view "$tag" --json isDraft --jq .isDraft 2>/dev/null)" = true ]; then
      gh release delete "$tag" --yes
    fi
    beta=()
    case "$version" in *-*) beta=(--prerelease) ;; esac
    printf '%s\n' "$notes" | gh release create "$tag" "$zip" --draft "${beta[@]}" \
      --target "$GITHUB_SHA" --title "$title" --notes-file -
    ;;
  *)
    sed -n '2,5s/^# \{0,1\}//p' "$0"
    exit 1
    ;;
esac
