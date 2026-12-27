#!/usr/bin/env bash
# Pack Wayleaf.exe as a folder that runs from any drive, on Windows:
#   package_portable.sh <wayleaf.exe> <out.zip>
set -euo pipefail
cd "$(dirname "$0")/.."
exe="$1"
out="$2"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
app="$stage/Wayleaf"
mkdir -p "$app/data"
cp "$exe" "$app/Wayleaf.exe"
cp data/geonames.db "$app/data/"
cp LICENSE "$app/LICENSE.txt"
python scripts/licences.py x86_64-pc-windows-msvc "$app/LICENCES-OF-PARTS.txt"

# Microsoft's C++ runtime, which not every computer has.
vswhere="$(cygpath -u 'C:\Program Files (x86)')/Microsoft Visual Studio/Installer/vswhere.exe"
vs="$(cygpath -u "$("$vswhere" -latest -products '*' -property installationPath | tr -d '\r')")"
crt=("$vs"/VC/Redist/MSVC/*/x64/Microsoft.VC*.CRT)
crt="${crt[${#crt[@]}-1]}"
for dll in msvcp140.dll msvcp140_1.dll vcruntime140.dll vcruntime140_1.dll; do
  cp "$crt/$dll" "$app/"
done

cat > "$app/portable.txt" <<'TXT'
Wayleaf, portable version

1. Copy this whole folder to your SSD.
2. Open Wayleaf.exe from there. It opens in your browser.
3. Choose the photo folder on the SSD.

Your trips are in the Trips folder, one folder each. Settings and downloaded
models are in WayleafData and SmritiData. The photo index is kept with your
photos, in a hidden .photovault folder.

Before unplugging the SSD, choose Settings, Close Wayleaf, and then use "Safely Remove
Hardware".

To update, copy the new files over the old ones and keep those folders.
Don't delete this file: it tells Wayleaf to keep everything on the drive.
TXT
sed -i 's/$/\r/' "$app/portable.txt"

mkdir -p "$(dirname "$out")"
out="$(cd "$(dirname "$out")" && pwd)/$(basename "$out")"
rm -f "$out"
(cd "$stage" && 7z a -tzip -bso0 "$out" Wayleaf)
ls -lR "$app"
ls -l "$out"
