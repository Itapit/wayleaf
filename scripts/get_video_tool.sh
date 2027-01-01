#!/usr/bin/env bash
# The program that makes videos small, for the tests: the file that Wayleaf
# offers to download on Linux. Its address and checksum are read from `FILM`.
set -euo pipefail
cd "$(dirname "$0")/.."
into=target/video-tool
[ -x "$into/ffmpeg" ] && { echo "$into/ffmpeg is already here"; exit 0; }
about="$(sed -n '/^pub const FILM/,/^};/p' src/ai/files.rs | sed '1,/^};/d')"
value() { sed -n "s/^ *$1: \"\(.*\)\",$/\1/p" <<<"$about"; }
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl -fsSL --retry 3 -o "$tmp/tool.zip" "$(value url)"
echo "$(value sha256)  $tmp/tool.zip" | sha256sum -c -
unzip -qj "$tmp/tool.zip" 'imageio_ffmpeg/binaries/ffmpeg-*' -d "$tmp/tool"
mkdir -p "$into"
chmod +x "$tmp"/tool/ffmpeg-*
mv "$tmp"/tool/ffmpeg-* "$into/ffmpeg"
ls -l "$into/ffmpeg"
