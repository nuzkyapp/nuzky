#!/usr/bin/env bash
# Builds the Flatpak of this checkout into packaging/flatpak/build: Nuzky_<version>_x86_64.flatpak, which GitHub's
# releases carry, and flathub/, the files for a pull request to Flathub. Both pass Flathub's own linter or this fails.
#
#     packaging/flatpak/build.sh            all of it
#     packaging/flatpak/build.sh sources    only the lists of packages and flathub/
#
# Needs flatpak, flatpak-builder, git, node, and python3 with aiohttp, tomlkit and PyYAML. It installs GNOME's runtime and
# SDK for this user, several gigabytes; SCOPE=--system uses those already installed for everyone.
set -euo pipefail
cd "$(dirname "$0")"
ID=app.nuzky.Nuzky
SCOPE="${SCOPE:---user}"
OUT="$PWD/build"
VERSION="$(node -p 'require("../../src-tauri/tauri.conf.json").version')"
# Generates the lists of Cargo and npm packages, since Flathub builds without the network.
TOOLS=https://github.com/flatpak/flatpak-builder-tools
TOOLS_COMMIT=9d86d336a39b9af38b86f114b6ce5820fe260f91

mkdir -p "$OUT/tools"
if [ "$(git -C "$OUT/tools" rev-parse HEAD 2>/dev/null)" != "$TOOLS_COMMIT" ] || [ ! -d "$OUT/tools/.git" ]; then
  git -C "$OUT/tools" init --quiet
  git -C "$OUT/tools" fetch --quiet --depth 1 "$TOOLS" "$TOOLS_COMMIT"
  git -C "$OUT/tools" checkout --quiet FETCH_HEAD
fi
python3 "$OUT/tools/cargo/flatpak-cargo-generator.py" ../../Cargo.lock -o cargo-sources.json
PYTHONPATH="$OUT/tools/node" python3 -m flatpak_node_generator npm ../../package-lock.json -o node-sources.json

# Flathub takes the source of the release's tag, not a checkout.
mkdir -p "$OUT/flathub"
cp cargo-sources.json node-sources.json "$OUT/flathub/"
COMMIT="${NUZKY_COMMIT:-$(git rev-parse HEAD)}" VERSION="$VERSION" python3 - "$ID.yml" "$OUT/flathub/$ID.yml" <<'PY'
import os, re, sys
manifest = open(sys.argv[1]).read()
source = f"""      - type: git
        url: https://github.com/nuzkyapp/nuzky.git
        tag: v{os.environ['VERSION']}
        commit: {os.environ['COMMIT']}
"""
manifest, checkouts = re.subn(r"      - type: dir\n        path: \.\./\.\.\n        skip: .*\n", source, manifest)
assert checkouts == 1, "the manifest has no checkout to replace"
manifest = re.sub(r"\A(#.*\n)+", "", manifest).replace("# docs/BUILDING.md,", "# https://github.com/nuzkyapp/nuzky/blob/main/docs/BUILDING.md,")
open(sys.argv[2], "w").write(manifest)
PY
echo '{"only-arches": ["x86_64"]}' > "$OUT/flathub/flathub.json"
if [ "${1:-}" = sources ]; then exit; fi

lint() {
  flatpak run --command=flatpak-builder-lint org.flatpak.Builder "$@"
}
flatpak remote-add "$SCOPE" --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install "$SCOPE" --noninteractive flathub org.flatpak.Builder
lint manifest "$OUT/flathub/$ID.yml"

# Another branch than Flathub's `stable` tells Nuzky that nobody updates this copy (crates/agent/src/flatpak.rs).
flatpak-builder "$SCOPE" --force-clean --install-deps-from=flathub --default-branch=github \
  --mirror-screenshots-url=https://dl.flathub.org/media --compose-url-policy=full \
  --state-dir="$OUT/state" --repo="$OUT/repo" "$OUT/app" "$ID.yml"
lint appstream "$OUT/app/files/share/metainfo/$ID.metainfo.xml"
lint builddir "$OUT/app"
lint repo "$OUT/repo"
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
  "$OUT/repo" "$OUT/Nuzky_${VERSION}_x86_64.flatpak" "$ID" github
ls -l "$OUT"/*.flatpak
