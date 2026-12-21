# Nuzky in the App Store and Google Play

What the store listings say and what the review teams need. The app is `mobile/`; its privacy section is on https://nuzky.app/privacy ("Nuzky on your phone"). Change this file with the app: a listing, a form or a review note that is not true is a reason for rejection.

## Listing

- Name: Nuzky
- Subtitle (iOS, 30 characters): Video editor with your own AI
- Short description (Play, 80 characters): Edit videos on your phone. Cut by the transcript, add captions, let AI edit.
- Category: Photo & Video (iOS), Video Players & Editors (Play).
- Keywords (iOS, 100 characters, no names of other products): video editor,captions,subtitles,cut,trim,transcript,vertical video,ai editor,talking head,vlog
- Support URL: https://github.com/nuzkyapp/nuzky/issues. Marketing URL: https://nuzky.app. Privacy policy: https://nuzky.app/privacy. Support email on Google Play: the contact on the privacy page.

Description:

> Nuzky edits your videos on your phone, the same way as Nuzky on your computer. Your videos stay on the phone: cutting, captions, transcription and export all run on it. AI editing sends what you ask, the pictures you attach, the transcript and a few frames to the AI you choose.
>
> Cut by deleting words from the transcript, remove retakes and pauses in one step, and add captions that highlight each word as you speak. Move, trim and split clips on a magnetic timeline, place pictures and B-roll in the frame, punch in on a sentence, grade every clip at once and add music that ducks under your voice.
>
> Tell AI what to change in your own words. Nuzky works with Claude on your own Anthropic API key or ChatGPT on your plan, and follows the editing style it learned from your videos.
>
> Export up to 4K, save to your photos and share to the apps you post in.

## Pictures

- iPhone 6.9" (1320 × 2868): what the iPhone 17 Pro Max simulator captures with `agent-device screenshot <file> --pixel-density 3`.
- Google Play: at least two phone screenshots, 9:16 and 1080 px or more on the short side, a feature graphic (1024 × 500, no transparency) and the 512 × 512 icon.
- Use the maintainer's own projects only with his consent; otherwise the sample project (Settings, Take the tour; Skip tour closes its card).

## Age rating

- Nothing in the app is violent, sexual, or about gambling, drugs or medicine. It has no purchases, no ads and no sharing between its users.
- Generative AI: yes. The AI answers in text and edits the user's video; it makes no pictures or video. The user talks to it with their own Anthropic or OpenAI account, whose rules and filters apply.
- Web access: the app has no browser. The AI can search the web, and it can add a picture from an address it finds.

Answer the questionnaires with these facts and take the rating they give; do not promise one here.

## App Privacy (iOS) and Data safety (Play)

- Data collected by the developer: none. The app sends no analytics or crash reports. Report a problem hands a file to the share sheet or opens the form on GitHub; the user sends it.
- The app links to the policy in Settings, Privacy, which also lists what leaves the phone and to whom, and to support in Settings, Help.
- What leaves the phone when the user sends a message to AI goes straight to the provider the user chose, Anthropic or OpenAI, under the user's own account: the message with the pictures attached to it, the user's editing style, the project's transcript, and frames of the video the AI looks at. Before the first of it the app names the company and what it gets, links to its privacy policy and asks to agree; without Agree nothing is sent.
  - iOS: not collected by the developer.
  - Play: Data safety asks about data shared with others. Google leaves out transfers the user starts and expects, which a message to the AI is. To be on the safe side declare "Photos and videos: Photos" (the frames and attached pictures) and "App activity: Other user-generated content" (messages and transcripts) as shared, optional, for app functionality.
- A sound search sends its words to Openverse, and a sound downloads from the site it is kept on. Models download from Hugging Face and GitHub.
- Encryption: HTTPS only, `ITSAppUsesNonExemptEncryption` is false. The key and the sign-in are in the Keychain on iOS and encrypted under the Android Keystore on Android.
- Deleting data: the app has no account. Deleting the app deletes what it keeps; a sign-out takes the ChatGPT sign-in back, and Remove key the Anthropic key.
- Tracking: none (`NSPrivacyTracking` false). Required-reason APIs are declared in `app.json` (`ios.privacyManifests`).

## Google Play declarations (App content)

Foreground services. Play asks for each type in the manifest what it does, what happens when it is interrupted, and a video of the steps that start it. Record the videos on a phone.

| Type | Use case in the form | What it does | If it is interrupted | Video |
|---|---|---|---|---|
| `mediaProcessing` | Media transcoding | Writes the video the user exports, and recognises its speech for captions and the transcript. The user starts each with a button, and the notification has its progress and Stop. | The export or the captions stop and have to start again. | Export › Export to Gallery, go to the home screen, open the notification |
| `dataSync` | Network transfer: Upload or download | Downloads the captions and face models the user asks for, and exchanges messages and frames with the AI that edits the user's project. On Android 14 also what `mediaProcessing` does later. | The download has to be continued, and the AI's edit stops half way. | Settings › Captions model › Download, go to the home screen, open the notification |
| `shortService` | Declare it only if the form lists it | Waits up to three minutes for the user to come back from OpenAI's sign-in page. | The sign-in has to start again. | AI for editing › ChatGPT › Sign in |

Photo and video permissions (`READ_MEDIA_IMAGES`, `READ_MEDIA_VIDEO`): Nuzky is a video editor, and New project shows the phone's library to pick several videos and photos in their order, filtered by album, kind and favourites. Picking and ordering media is its core use, which the system's photo picker does not cover.

Also on the App content page: no ads, no account needed for the app (AI editing needs the reviewer's own key, below), target audience 18 and over or as the age rating says, not a news, health or finance app.

## Notes for App Review

- No account is needed. After the speech and face models download from Settings, everything works offline but AI editing and the search for sounds online; the built-in sounds are in the app.
- AI needs the reviewer's own Anthropic API key (Settings › AI for editing › Claude) or a ChatGPT sign-in. Choosing one first asks to agree to what goes to Anthropic or OpenAI. Provide a key with a small spending limit in the review notes; never commit it.
- The microphone records a voiceover: in a project, Voiceover in the dock asks for it, and it is open only while that panel is. The recording stays on the phone, so it is no collected data on either store.
- Work goes on in the background as `BGContinuedProcessingTask`s, each started by the user's tap: exports, captions and transcripts, model downloads and AI edits. Exports and speech recognition ask for the GPU with the entitlement `com.apple.developer.background-tasks.continued-processing.gpu`. The App ID has Background GPU Access, so the distribution profile EAS makes carries it.
- `com.apple.developer.kernel.increased-memory-limit` is for speech recognition and 4K video on phones with little memory.
- The app plays sound only after a tap on Play and has no background audio mode.

## Before submitting

- Publish the source of the FFmpeg version Settings, Licences names, with `scripts/ios/build-ffmpeg.sh` and `scripts/android/build-ffmpeg.sh`, on the release the app is built from: its licence, the LGPL, asks for both.
- iOS: `bash scripts/ios/testflight.sh` builds the Release configuration with EAS on the Mac and uploads it to TestFlight (see `mobile/README.md`). The version is `expo.version` in `mobile/app.json`, the workspace's in `Cargo.toml` without its `-alpha`; EAS raises the build number on every build. A version in a store can only go up.
- iOS, once: add Increased Memory Limit to the App ID, or sign in to Apple when EAS asks, so the next profile has it.
- Android: `bash scripts/android/play.sh` builds a signed App Bundle with EAS on the Mac and sends it to internal testing as a draft. EAS raises `versionCode`. Play requires 16 KB page alignment, which the engine's libraries have.
- Android, once: `eas credentials` makes the upload key and takes the service account's key, both kept on EAS. Google Play takes the first bundle of a new app only by hand: `BUILD_ONLY=1 bash scripts/android/play.sh`, then upload `mobile/build/nuzky.aab` in the console.
- The maintainer's steps in the consoles: the trader status for the EU in App Store Connect, developer verification in Play Console, and closed testing with testers if Google asks a new account for it.
- On release day, not before: store links on nuzky.app (`site/components/GetNuzky.tsx` tells phones that Nuzky runs on computers), the comparisons in `site/lib/comparisons.ts` and `README.md`, which say there is no phone app.
