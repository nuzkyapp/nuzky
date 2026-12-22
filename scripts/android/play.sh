#!/usr/bin/env bash
# Builds the phone app for Android on this Mac with EAS as a signed App Bundle and sends it to Google Play's internal
# testing. The upload key and Play's service account are kept on EAS, never here. With BUILD_ONLY=1 it stops at
# mobile/build/nuzky.aab, as for the first upload, which Google Play takes only by hand.
set -euo pipefail
cd "$(dirname "$0")/../.."
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
bash scripts/android/build-engine.sh
cd mobile
npm ci --no-audit --no-fund
eas build --platform android --profile production --local --output build/nuzky.aab
[ -n "${BUILD_ONLY:-}" ] || eas submit --platform android --profile production --path build/nuzky.aab
