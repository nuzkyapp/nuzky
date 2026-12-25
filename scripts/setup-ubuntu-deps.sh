#!/usr/bin/env bash
# Installs the build dependencies on Ubuntu 24.04. CI uses this script, so it is the list that is known to work.
# Packages named as arguments are installed with them.
set -euo pipefail

packages=(libwebkit2gtk-4.1-dev libasound2-dev clang cmake pkg-config
  ffmpeg libavcodec-dev libavformat-dev libavutil-dev libswscale-dev
  libswresample-dev libavfilter-dev libavdevice-dev libx264-dev
  patchelf libfuse2t64 librsvg2-bin libvulkan1 mesa-vulkan-drivers libvulkan-dev glslc "$@")

if [[ ${GITHUB_ACTIONS:-} == true ]]; then
  # GitHub's Azure mirror sometimes serves a package every 10 s, and the install then took the job's whole hour.
  # The runner's ubuntu.sources reads its mirrors from apt-mirrors.txt, so each attempt pins one of them.
  # kernel.org's full mirror is outside ubuntu.com, for when the runners reach none of Canonical's hosts.
  # NUZKY_APT_CACHE names a folder .github/actions/linux-rust keeps between runs, with the package lists and packages of
  # a machine of the same image, so nothing is downloaded.
  apt=()
  # A runner is thrown away after its job: nobody reads its manuals, restarts its services or needs its disk after a crash.
  sudo rm -f /var/lib/man-db/auto-update
  printf 'force-unsafe-io\n' | sudo tee /etc/dpkg/dpkg.cfg.d/runner > /dev/null
  export NEEDRESTART_SUSPEND=1
  if [[ -n ${NUZKY_APT_CACHE:-} ]]; then
    mkdir -p "$NUZKY_APT_CACHE"/{lists,archives}/partial
    apt=(-o "Dir::State::lists=$NUZKY_APT_CACHE/lists" -o "Dir::Cache::archives=$NUZKY_APT_CACHE/archives")
    if [[ -e $NUZKY_APT_CACHE/complete ]]; then
      if sudo --preserve-env=NEEDRESTART_SUSPEND apt-get "${apt[@]}" install -y --no-download "${packages[@]}"; then
        echo "Installed the kept packages in $SECONDS s"
        exit 0
      fi
      echo '::warning::The kept packages could not be installed; downloading them again'
      sudo dpkg --configure -a || true
      sudo apt-get -f install -y || true
    fi
  fi
  for mirror in http://azure.archive.ubuntu.com/ubuntu/ https://archive.ubuntu.com/ubuntu/ https://security.ubuntu.com/ubuntu/ \
    https://mirrors.edge.kernel.org/ubuntu/; do
    printf '%s\n' "$mirror" | sudo tee /etc/apt/apt-mirrors.txt
    if sudo timeout --kill-after=10s 60s apt-get "${apt[@]}" update && \
      sudo timeout --kill-after=10s 180s apt-get "${apt[@]}" install -y --download-only "${packages[@]}"; then
      # Only downloads may be interrupted; dpkg runs without a timeout or further network access.
      sudo --preserve-env=NEEDRESTART_SUSPEND apt-get "${apt[@]}" install -y --no-download "${packages[@]}"
      if [[ -n ${NUZKY_APT_CACHE:-} ]]; then
        sudo rm -rf "$NUZKY_APT_CACHE"/{lists,archives}/{partial,lock}
        sudo chown -R "$(id -u)" "$NUZKY_APT_CACHE"
        touch "$NUZKY_APT_CACHE/complete"
      fi
      exit 0
    fi
    echo "::warning::Package download failed or timed out on $mirror"
  done
  echo '::error::Could not download Ubuntu dependencies from any of the four mirrors.'
  exit 1
fi

sudo apt-get update
sudo apt-get install -y "${packages[@]}"
