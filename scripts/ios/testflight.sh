#!/usr/bin/env bash
# Builds the phone app for iPhone on this Mac with EAS and sends it to TestFlight.
set -euo pipefail
cd "$(dirname "$0")/../.."
npm --prefix mobile ci --no-audit --no-fund
ONLY=ios-arm64 bash scripts/ios/build-engine.sh
cd mobile
eas build --platform ios --profile production --local --output build/nuzky.ipa
eas submit --platform ios --profile production --path build/nuzky.ipa
