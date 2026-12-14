#!/usr/bin/env bash
# Builds the phone app for iPhone on this Mac with EAS and sends it to TestFlight.
set -euo pipefail
cd "$(dirname "$0")/../.."
ONLY=ios-arm64 bash scripts/ios/build-engine.sh
cd mobile
npm ci --no-audit --no-fund
eas build --platform ios --profile production --local --output build/nuzky.ipa
eas submit --platform ios --profile production --path build/nuzky.ipa
