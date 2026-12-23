#!/usr/bin/env bash
# Turns a clip into a reel with a spoken commentary and its captions, using only the command line.
#
#   bash commentary_reel.sh <clip> "<commentary in English>" <new-project.nuzky> <video.mp4>
#
# NUZKY names the program when `nuzky` is not on the PATH.
set -euo pipefail
[ $# = 4 ] || { sed -n '2,6s/^# \{0,1\}//p' "$0"; exit 1; }
nuzky=${NUZKY:-nuzky}
clip=$1 commentary=$2 project=$3 video=$4

"$nuzky" new "$project" "$clip"
"$nuzky" read-aloud "$project" "$commentary" --voice en-heart --at 0.5 --captions
"$nuzky" frame "$project" 1.5 "${video%.*}-check.png" 540
"$nuzky" render "$project" "$video" --preset reels
