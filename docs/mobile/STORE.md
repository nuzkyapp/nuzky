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

> Nuzky edits your videos on your phone, the same way as Nuzky on your computer. Your videos stay on your own devices: cutting, captions, transcription and export all run on the phone. AI editing sends what you ask, the pictures you attach, the transcript and a few frames to the AI you choose.
>
> Cut by deleting words from the transcript, remove retakes and pauses in one step, and add captions that highlight each word as you speak. Move, trim and split clips on a magnetic timeline, place pictures and B-roll in the frame, punch in on a sentence, grade every clip at once and add music that ducks under your voice.
>
> Tell AI what to change in your own words. Nuzky works with Claude on your own Anthropic API key, the models of OpenRouter on your own key there, or ChatGPT on your plan, and follows the editing style it learned from your videos.
>
> Export up to 4K, save to your photos and share to the apps you post in.

## Pictures

- iPhone 6.9" (1320 × 2868): what the iPhone 17 Pro Max simulator captures with `agent-device screenshot <file> --pixel-density 3`.
- Google Play: at least two phone screenshots, 9:16 and 1080 px or more on the short side, a feature graphic (1024 × 500, no transparency) and the 512 × 512 icon.
- Use the maintainer's own projects only with his consent; otherwise a project made from a video of your own.

## Age rating

- Nothing in the app is violent, sexual, or about gambling, drugs or medicine. It has no purchases, no ads and no sharing between its users.
- Generative AI: yes. The AI answers in text and edits the user's video, and it makes sound effects and instrumental music from a description, no voices; it makes no pictures or video. The user talks to it with their own Anthropic, OpenRouter or OpenAI account, whose rules and filters apply.
- Web access: the app has no browser. The AI can search the web, and it can add a picture from an address it finds.

Answer the questionnaires with these facts and take the rating they give; do not promise one here.

## App Privacy (iOS) and Data safety (Play)

The developer collects data only from users who sign in to the optional Nuzky account or allow it in Help improve Nuzky, and what a user sends in a report. All of it goes to account.nuzky.app over HTTPS. `ios.privacyManifests` in `mobile/app.json` declares the same types; change both together.

| Data | When | App Privacy (iOS) | Data safety (Play) | Linked to the user | Purpose |
|---|---|---|---|---|---|
| Email address and the account's id | Signed in to the Nuzky account | Contact Info: Email Address; Identifiers: User ID | Personal info: Email address, User IDs | Yes | App functionality, account management |
| Name | Signed in to the Nuzky account with Apple or Google | Contact Info: Name | Personal info: Name | Yes | App functionality, account management |
| Web address of the profile picture | Signed in to the Nuzky account with Google | Other Data | Personal info: Other info | Yes | App functionality, account management |
| The devices signed in to the account: an id, name, kind, a computer's addresses in the user's own network, the fingerprint of a public key and when each was last seen | Signed in to the Nuzky account; until a sign-out on the device, 60 days after its last use | Identifiers: Device ID; Other Data | Device or other IDs | Yes | App functionality |
| Your style (EDIT.md) and My caption styles, with their history of 90 days | Signed in to the Nuzky account | User Content: Other User Content | App activity: Other user-generated content | Yes | App functionality |
| IP address and browser of a sign-in | Until the user signs out there | Other Data | Covered by Personal info: User IDs | Yes | App functionality (security) |
| Which features are used and how often | Problems and usage is on | Usage Data: Product Interaction | App activity: App interactions | No | Analytics |
| Crashes, errors, how long jobs take, the phone's model, system and memory, the formats of a failed job's files | Problems and usage is on, or the user sends a crash report | Diagnostics: Crash Data, Performance Data, Other Diagnostic Data | App info and performance: Crash logs, Diagnostics, Other app performance data | No | Analytics, app functionality |
| What the user writes to the AI, what it answers and the tools it calls | AI conversations is on; one answer when the user reports it | User Content: Other User Content | App activity: Other user-generated content | No | Analytics, app functionality |
| A random number of the installation | With each of the three rows above | Diagnostics: Other Diagnostic Data | Device or other IDs | No | Analytics |

- Every type is optional: both choices of Help improve Nuzky are off until the user turns them on, and Nuzky works without an account. App Privacy takes one answer per type, so Other User Content is declared as linked.
- Nothing is used for tracking or shared by the developer. The phone never sends videos, sound, frames, transcripts, or the names of projects and files to the developer; an AI conversation can quote what is said in a video.
- Projects with their videos go between the phone and the user's own computer when both are signed in to the same Nuzky account. They go straight between the two over the user's own network, encrypted, and never through account.nuzky.app, so neither store counts them as collected by the developer or shared. The account only tells the phone where the computer is.
- Report a problem hands a file to the share sheet or opens the form on GitHub; the user sends it.
- The app links to the policy in Settings, Privacy, which also lists what leaves the phone and to whom, and to support in Settings, Help.
- What leaves the phone when the user sends a message to AI goes straight to the provider the user chose, Anthropic, OpenRouter or OpenAI, under the user's own account: the message with the pictures attached to it, the user's editing style, the project's transcript, and frames of the video the AI looks at. OpenRouter passes it to a company that runs the chosen model, and the words of a web search can go to a search service it uses, such as Exa. When the user or the AI has a sound made, OpenRouter gets its description and passes it to ByteDance (effects) or Google (music). Before the first of it the app names the company and what it gets, links to its privacy policy and asks to agree; without Agree nothing is sent. After an update that changes how the style is written, the provider the user agreed to and edits with gets the user's own style rules once more, without a message, to rewrite them.
  - iOS: not collected by the developer.
  - Play: Data safety asks about data shared with others. Google leaves out transfers the user starts and expects, which a message to the AI is. To be on the safe side declare "Photos and videos: Photos" (the frames and attached pictures) and "App activity: Other user-generated content" (messages and transcripts) as shared, optional, for app functionality.
- A sound search sends its words to Openverse, and a sound downloads from the site it is kept on. Models download from Hugging Face and GitHub.
- Encryption: HTTPS only, `ITSAppUsesNonExemptEncryption` is false. The key and the sign-in are in the Keychain on iOS and encrypted under the Android Keystore on Android.
- Deleting data: yes, the user can ask for it. The account goes in the app with Settings, Nuzky account, Delete account, which opens the account's page inside the app, where the user confirms; the sessions, the devices, the style, the caption styles and their history go at once, Apple's token of a user who signed in with Apple is revoked (App Review guideline 5.1.1(v)), and the copies in the backups expire. What Help improve Nuzky sent goes with Settings, Privacy, Delete what was sent, and by itself after 90 days. Deleting the app deletes what it keeps on the phone; a sign-out takes the ChatGPT sign-in back, and Remove key the Anthropic or OpenRouter key.
- The web address for deleting an account that Play asks for: https://nuzky.app/privacy#deleting-your-data. It names the steps, what goes and what stays how long, and leads to https://account.nuzky.app/account.
- How accounts are made (Play): OAuth (Apple, Google), and username and other authentication, a code sent to the email address. No password is needed; a user who has one, or sets one, can use it too, so tick username and password as well.
- App Store guideline 4.8: the phone offers Google for the Nuzky account only beside Sign in with Apple, which can hide the email address. The app tells the account server that a phone asks (`app=phone`), and while the server has no Sign in with Apple its pages leave Google out too, and `GET /api/auth/sign-in/options?app=phone` says so.
- Tracking: none (`NSPrivacyTracking` false). Required-reason APIs are declared in `app.json` (`ios.privacyManifests`).

## Google Play declarations (App content)

Foreground services. Play asks for each type in the manifest what it does, what happens when it is interrupted, and a video of the steps that start it. Record the videos on a phone.

| Type | Use case in the form | What it does | If it is interrupted | Video |
|---|---|---|---|---|
| `mediaProcessing` | Media transcoding | Writes the video the user exports, and recognises its speech for captions and the transcript. The user starts each with a button, and the notification has its progress and Stop. | The export or the captions stop and have to start again. | Export › Export to Gallery, go to the home screen, open the notification |
| `dataSync` | Network transfer: Upload or download | Downloads the captions and face models the user asks for, and exchanges messages and frames with the AI that edits the user's project, and waits for a sound the user has AI make. On Android 14 also what `mediaProcessing` does later. | The download has to be continued, the AI's edit stops half way, and the sound has to be made again. | Settings › Captions model › Download, go to the home screen, open the notification |
| `shortService` | Declare it only if the form lists it | Waits up to three minutes for the user to come back from the sign-in page of ChatGPT or of the Nuzky account. | The sign-in has to start again. | AI for editing › ChatGPT › Sign in |

Camera (`CAMERA`): only to scan the sign-in code a computer shows, while that screen is open. The picture is read on the phone and neither kept nor sent.

Photo and video permissions (`READ_MEDIA_IMAGES`, `READ_MEDIA_VIDEO`): Nuzky is a video editor, and New project shows the phone's library to pick several videos and photos in their order, filtered by album, kind and favourites. Picking and ordering media is its core use, which the system's photo picker does not cover.

AI-generated content: the AI's chat answers in text. Under each answer a flag opens Report this answer, which sends the part of it the user leaves, with what is wrong with it, to the developer without leaving the app. A sound made by AI has Report this sound under `…` in the sound library, which sends its description the same way.

Also on the App content page: no ads, no account needed for the app (App access: AI editing needs the reviewer's own key, below, and the optional Nuzky account a sign-in of its own), target audience 18 and over or as the age rating says, not a news, health or finance app.

## Notes for App Review

- No account is needed. The optional Nuzky account keeps the user's editing style and caption styles the same on their computer and phone, and lets the two find each other to copy projects. Settings › Nuzky account signs in, or creates one, with Apple, with Google or with a 6-digit code sent by email. The reviewer cannot read our email, so give them an account with a password: sign in once with a code, set the password at https://account.nuzky.app/account, and tell the reviewer to choose Use a password instead on the sign-in page. Never commit the password. Delete account is on the same screen, and revokes Apple's token of an account that signed in with Apple.
- Camera: only to sign in by scanning the code that Nuzky shows on a computer where the user is signed in already. Every other way to sign in works without it, and the reviewer needs no computer.
- Local Network: once the user is signed in to the Nuzky account, the phone looks for the user's own computer, signed in to the same account, to copy projects and their videos between the two. It connects to the addresses the computer told the account and to nothing else on the network. Without the permission everything but this copying works.
- Help improve Nuzky asks once, at the second start, whether the app may send crashes and usage or AI conversations to the developer. Both are off until turned on, and Settings › Privacy shows and deletes what was sent.
- After the speech and face models download from Settings, everything works offline but AI editing, making sounds with AI, the search for sounds online and the first time a feature needs a larger model, such as putting the person of a cover in front of its text; the built-in sounds are in the app.
- AI needs the reviewer's own Anthropic API key (Settings › AI for editing › Claude), an OpenRouter key (› OpenRouter) or a ChatGPT sign-in. Choosing one first asks to agree to what goes to Anthropic, OpenRouter or OpenAI. The OpenRouter key also makes sounds (in a project, Audio › Music or Sound effects › Make a sound), each for a few cents of its credit; the app says about how much first and sells nothing itself. Provide a key with a small spending limit in the review notes; never commit it.
- The microphone records a voiceover: in a project, Voiceover in the dock asks for it, and it is open only while that panel is. The recording stays on the phone and, on an iPhone, in the user's own iCloud backup, so it is no collected data on either store.
- Work goes on in the background as `BGContinuedProcessingTask`s, each started by the user's tap: exports, captions and transcripts, model downloads, AI edits and sounds AI makes. Exports and speech recognition ask for the GPU with the entitlement `com.apple.developer.background-tasks.continued-processing.gpu`. The App ID has Background GPU Access, so the distribution profile EAS makes carries it.
- `com.apple.developer.kernel.increased-memory-limit` is for speech recognition and 4K video on phones with little memory.
- `com.apple.developer.applesignin` keeps Sign in with Apple on for the App ID. The account server signs people in through it, and `eas build` turns off every capability it knows that the app does not ask for.
- The app plays sound only after a tap on Play and has no background audio mode.

## Before submitting

- Deploy in this order: the account server (`account/deploy/README.md`), with Sign in with Apple configured; then nuzky.app, whose privacy policy describes the account, its devices and the reports; then submit the app. Check that https://account.nuzky.app/sign-in?app=phone shows Continue with Apple above Continue with Google and that https://account.nuzky.app/api/auth/sign-in/options?app=phone answers `{"apple":true,"google":true}`.
- Publish the source of the FFmpeg version Settings, Licences names, with `scripts/ios/build-ffmpeg.sh`, `scripts/android/build-ffmpeg.sh`, `scripts/android/ffmpeg-p010.patch` and `scripts/fetch-archive.sh`, on the GitHub release of the app's `mobile-v<version>` tag, always a pre-release (see [Releasing the phone app](../BUILDING.md#releasing-the-phone-app)): its licence, the LGPL, asks for them.
- iOS: `bash scripts/ios/testflight.sh` builds the Release configuration with EAS on the Mac and uploads it to TestFlight (see `mobile/README.md`). The version is `expo.version` in `mobile/app.json`, the phone app's own (see [Releasing the phone app](../BUILDING.md#releasing-the-phone-app)); EAS raises the build number on every build. A version in a store can only go up.
- iOS, once: add Increased Memory Limit to the App ID, or sign in to Apple when EAS asks, so the next profile has it.
- Android: `bash scripts/android/play.sh` builds a signed App Bundle with EAS on the Mac and sends it to internal testing as a draft. EAS raises `versionCode`. Play requires 16 KB page alignment, which the engine's libraries have.
- Android, once: `eas credentials` makes the upload key and takes the service account's key, both kept on EAS. Google Play takes the first bundle of a new app only by hand: `BUILD_ONLY=1 bash scripts/android/play.sh`, then upload `mobile/build/nuzky.aab` in the console.
- The maintainer's steps in the consoles: the trader status for the EU in App Store Connect, developer verification in Play Console, and closed testing with testers if Google asks a new account for it.
- On release day, not before: store links on nuzky.app (`site/components/GetNuzky.tsx` tells phones that Nuzky runs on computers), the comparisons in `site/lib/comparisons.ts` and `README.md`, which say there is no phone app.
