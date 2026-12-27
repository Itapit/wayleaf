#!/usr/bin/env bash
# Get the place names (GeoNames, 1,000 people or more) that ship with
# Wayleaf: Smriti's own pack, checked against its checksum.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -s data/geonames.db ] && { echo "data/geonames.db is already here"; exit 0; }
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL --retry 3 -o "$tmp/places.zip" \
  https://github.com/Itapit/photovault/releases/download/assets-v1/Smriti-Places.zip
echo "c095ec963276f1ddaa8d300ef9a7670d888a27f01b2b4e8ba7558ad414cdf81d  $tmp/places.zip" | sha256sum -c -
# Git's shell on Windows comes without unzip.
if command -v unzip >/dev/null; then
  unzip -qo "$tmp/places.zip" data/geonames.db -d .
else
  7z x -y -bso0 "$tmp/places.zip" data/geonames.db
fi
ls -l data/geonames.db
