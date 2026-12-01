# Nuzky for iPhone (prototype)

A spike that runs Nuzky's own engine on the phone: the preview, export and Czech captions happen on the iPhone, with no computer or server. It builds only the editor (design 07 and 32), captions (25) and export (27, 28) from `docs/mobile` on the `docs/mobile-design` branch. It is not a product: do not ship it.

The shell is Expo with `@expo/ui`, so bars, the dock, panels and sheets are the system's Liquid Glass on iOS 26 and later, and solid elsewhere. The engine is `crates/mobile`, a static library behind three C functions (`nz_call`, `nz_listen`, `nz_free`, in `modules/nuzky-engine/ios/nuzky.h`) that the Expo module `modules/nuzky-engine` calls. The preview is drawn by the same renderer as on the desktop and shown in a native layer; JavaScript never touches pixels.

On iOS, plugins are compiled out (QuickJS does not build there), and the app starts no MCP server, agents, yt-dlp, updates or Edit from your phone: those live in `src-tauri`, `crates/agent` and the MCP server, which the iPhone build does not include. FFmpeg for iOS is LGPL only, without x264 or x265; export encodes with VideoToolbox.

## Build

On a Mac with Xcode, Rust's `aarch64-apple-ios` and `aarch64-apple-ios-sim` targets and Node:

```sh
bash scripts/ios/build-engine.sh        # FFmpeg for iOS on first run, then NuzkyEngine.xcframework
cd mobile && npm ci && npx expo prebuild -p ios && (cd ios && pod install)
cd ios && xcodebuild -workspace Nuzky.xcworkspace -scheme Nuzky -configuration Release \
  -destination 'platform=iOS Simulator,name=iPhone 17' ONLY_ACTIVE_ARCH=YES ARCHS=arm64 build
```

Run `pod install` again after `build-engine.sh` changes which slices the framework has. `ONLY=ios-arm64-simulator bash scripts/ios/build-engine.sh` builds only the simulator slice.

## Measure

`nuzky://bench` runs the measurements on whatever runs the app, three times each: export of the first 30 s of `Documents/bench/video.mov` at 1080p and 4K, captions of `Documents/bench/speech.mov` (Czech) with each Whisper model with and without the word timing model, and 20 s of preview playback with seeks. It writes `Documents/bench/result.json`. The same code runs on a Mac:

```sh
cargo run --release --example bench -p nuzky-mobile -- <data dir> <cache dir> <video> <speech> <result.json>
```

`nuzky://models?models=base,small` downloads models, `nuzky://background?task=export|captions` starts one export or recognition for testing what happens in the background, and holding the project title for two seconds runs a short demo: open, play, captions, play, export to Photos.

`scripts/ios/compare-export.py <source> <export> [seconds] [desktop export]` compares an export with FFmpeg's reading of the source: length, orientation, sound offset and which source frame each exported frame shows.
