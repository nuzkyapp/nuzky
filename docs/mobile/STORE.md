# Nuzky in the App Store and Google Play

What the store listings say and what the review teams need. The app is `mobile/`; its privacy section is on https://nuzky.app/privacy ("Nuzky on your phone").

## Listing

- Name: Nuzky
- Subtitle (iOS, 30 characters): Video editor with your own AI
- Short description (Play, 80 characters): Edit videos on your phone. Cut by the transcript, add captions, let AI edit.
- Category: Photo & Video (iOS), Video Players & Editors (Play). Age rating: 4+ / Everyone.
- Keywords (iOS, 100 characters): video editor,captions,subtitles,cut,transcript,reels,shorts,tiktok,ai editor,talking head

Description:

> Nuzky edits your videos on your phone, the same way as Nuzky on your computer. Your videos stay on the phone: cutting, captions, transcription and export all run on it. AI editing sends what you ask, the transcript and a few frames to the AI you choose.
>
> Cut by deleting words from the transcript, remove retakes and pauses in one step, and add captions that highlight each word as you speak. Move, trim and split clips on a magnetic timeline, place pictures and B-roll in the frame, punch in on a sentence, grade every clip at once and add music that ducks under your voice.
>
> Tell AI what to change in your own words. Nuzky works with Claude on your own Anthropic API key or ChatGPT on your plan, and follows the editing style it learned from your videos.
>
> Export up to 4K and post straight to TikTok, Instagram and YouTube Shorts.

## Screenshots

The iPhone 6.9" size (1320 × 2868) is what the iPhone 17 Pro Max simulator captures with `agent-device screenshot <file> --pixel-density 3`. Use the maintainer's own projects only with his consent; otherwise the sample project (Settings, Take the tour; Skip tour closes its card).

## App Privacy (iOS) and Data safety (Play)

- Data collected by the developer: none. The app sends no analytics or crash reports. Report a problem hands a file to the share sheet or opens the form on GitHub; the user sends it.
- The app links to the policy in Settings, Privacy, which also lists what leaves the phone and to whom, and to support in Settings, Help.
- Data shared with third parties at the user's request: when the user sends a message to AI, their message, the project's transcript and frames the AI inspects go to the provider the user chose (Anthropic or OpenAI). On iOS this is not "collected" by the developer; on Play declare "User content: other user-generated content, shared, optional, user-initiated, not stored by the developer".
- Encryption: standard HTTPS only, `ITSAppUsesNonExemptEncryption` is false.
- Tracking: none (`NSPrivacyTracking` false). Required-reason APIs are declared in `app.json` (`ios.privacyManifests`).

## Notes for App Review

- No account is needed. Everything except AI works offline after the speech and face models download from Settings.
- AI needs the reviewer's own Anthropic API key (Settings › AI for editing › Claude) or a ChatGPT sign-in. The app explains before the first use what it sends to the provider. Provide a key with a small spending limit in the review notes; never commit it.
- Background export uses `BGContinuedProcessingTask` with the GPU entitlement `com.apple.developer.background-tasks.continued-processing.gpu`. The App ID has Background GPU Access, so the distribution profile EAS makes carries it.

## Before submitting

- Publish the source of the FFmpeg version Settings, Licences names, with `scripts/ios/build-ffmpeg.sh` and `scripts/android/build-ffmpeg.sh`, on the release the app is built from: its licence, the LGPL, asks for both.
- iOS: `bash scripts/ios/testflight.sh` builds the Release configuration with EAS on the Mac and uploads it to TestFlight (see `mobile/README.md`). The version is `expo.version` in `mobile/app.json`, the workspace's in `Cargo.toml` without its `-alpha`; EAS raises the build number on every build.
- Android: `scripts/android/build-engine.sh`, then a release AAB (`./gradlew bundleRelease` in `mobile/android`) signed with the upload key, `android.versionCode` raised on every upload. Play requires 16 KB page alignment, which the engine's libraries have.
