#!/usr/bin/env bash
# Builds a package that exports nuzky_main and nuzky_trapped as a library with the small C program of blood/app/program
# around it: scripts/blood-app.sh <package> <folder> [flags of blood build]. The folder gets libnuzky.dylib and nuzky-app.
#
# A folder called *.app becomes a macOS app that runs on its own: with its icon, fonts, licences, document types, the
# `nuzky` command and the libraries it links or opens, signed only ad hoc. It is neither installed nor opened, so the system does not know it:
#   scripts/blood-app.sh nz.nuzky ~/Desktop/Nuzky.app --release
#
# Only --release, which is for users, optimises the whole program at once when it is linked. That takes most of a build
# after a small change, so every other build leaves it out. `--release --lto off` is a release without it, to try one sooner.
# `--dev` optimises nothing: the quickest build, of an app that is slower.
#
# NUZKY_APART=nuzky-blood makes a copy to try beside the installed Nuzky: called as its folder is, with its data and cache in
# folders of that name, without updates, and without taking over Nuzky's files.
set -euo pipefail
cd "$(dirname "$0")/.."
package=$1 out=$2
shift 2
case " $* " in
  *" --release "* | *" --dev "* | *" --lto"*) ;;
  *) set -- --lto off "$@" ;;
esac
# Blood answers at once when nothing changed, but only while the file it wrote is as it left it. So it writes one that
# stays here, and the folder gets a copy, which is changed and signed.
kept=target/blood/$package$(printf %s "$*" | tr -cs a-z0-9 -)
mkdir -p "$kept"
if [[ $out != *.app ]]; then
  mkdir -p "$out"
  programs=$out libraries=$out rpath=@loader_path
else
  rm -rf "$out"
  programs=$out/Contents/MacOS libraries=$out/Contents/Frameworks resources=$out/Contents/Resources
  mkdir -p "$programs" "$libraries" "$resources"
  rpath=@executable_path/../Frameworks
fi
PATH="$HOME/.blood/bin:$PATH" blood build "$package" --emit cdylib "$@" -o "$kept/libnuzky.dylib"
cp -c "$kept/libnuzky.dylib" "$libraries/libnuzky.dylib"
install_name_tool -id @rpath/libnuzky.dylib "$libraries/libnuzky.dylib" 2> /dev/null
cc -std=c23 -Wall -Wextra ${NUZKY_APART:+"-DNUZKY_APART=\"$NUZKY_APART\""} -mmacosx-version-min=15.0 blood/app/program/main.c -L"$libraries" -lnuzky -Wl,-rpath,"$rpath" -o "$programs/nuzky-app"
if [[ $out != *.app ]]; then
  codesign --force --sign - "$libraries/libnuzky.dylib" 2> /dev/null
  exit
fi

# The libraries it links, those these link, and ONNX Runtime, which it opens beside itself.
python3 scripts/blood-deps/bundle.py "$libraries" libnuzky.dylib blood/vision/vendor/lib/libonnxruntime.1.dylib

mkdir -p "$resources/bin" "$resources/fonts" "$resources/licenses"
install -m 755 packaging/command/nuzky "$resources/bin/nuzky"
cp "assets/fonts/inter/Inter[opsz,wght].ttf" "$resources/fonts/Inter.ttf"
cp assets/fonts/geistmono/GeistMono-Variable.woff2 "$resources/fonts/GeistMono.woff2"
node -p "require('./assets/fonts/manifest.json').filter((f) => f.family !== 'Inter').map((f) => f.file).join('\n')" | while read -r file; do
  mkdir -p "$resources/fonts/texts/$(dirname "$file")"
  cp "assets/fonts/$file" "$resources/fonts/texts/$file"
done
cp blood/ui/fonts/lucide.woff2 "$resources/fonts/lucide.woff2"
cp src-tauri/icons/icon.icns "$resources/Nuzky.icns"
cp LICENSE "$resources/licenses/Nuzky.txt"
for font in assets/fonts/*/; do
  for text in "$font"OFL.txt "$font"LICENSE*; do [ ! -f "$text" ] || cp "$text" "$resources/licenses/font-$(basename "$font").txt"; done
done
for text in blood/ui/fonts/*LICENSE* blood/skia/LICENSE-*; do [ ! -f "$text" ] || cp "$text" "$resources/licenses/$(basename "$text").txt"; done
for made in blood/*/vendor/.made-of; do
  for library in $(cat "$made"); do name=$(basename "$library"); cp -Rn "$library/licenses/" "$resources/licenses/${name%-*}/" || true; done
done

version=$(node -p "require('./src-tauri/tauri.conf.json').version")
commit=$(git rev-parse --short=7 HEAD 2> /dev/null || echo unknown)
sed "s/@VERSION@/$version/; s/@SHORT@/${version%%-*}/; s/@COMMIT@/$commit/" blood/app/program/Info.plist > "$out/Contents/Info.plist"
if [[ -n ${NUZKY_APART:-} ]]; then
  name=$(basename "$out" .app)
  plutil -replace CFBundleIdentifier -string "app.nuzky.apart.$NUZKY_APART" "$out/Contents/Info.plist"
  for key in CFBundleName CFBundleDisplayName; do plutil -replace "$key" -string "$name" "$out/Contents/Info.plist"; done
  for key in CFBundleDocumentTypes UTExportedTypeDeclarations; do plutil -remove "$key" "$out/Contents/Info.plist"; done
fi
plutil -lint -s "$out/Contents/Info.plist"
printf 'APPL????' > "$out/Contents/PkgInfo"

for library in "$libraries"/*.dylib; do codesign --force --sign - "$library" 2> /dev/null; done
codesign --force --sign - --entitlements src-tauri/Entitlements.plist "$out" 2> /dev/null
codesign --verify --strict --deep "$out"
