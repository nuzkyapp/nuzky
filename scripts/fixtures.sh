#!/usr/bin/env bash
# Creates the media and models that `cargo test -- --ignored` and scripts/repro.py read from tmp-test/.
# Media are synthetic (FFmpeg test patterns, espeak-ng speech) or public-domain recordings pinned by SHA-256;
# nothing is committed.
# Models are downloaded and media made once per machine, in ~/.cache/nuzky/deps/fixtures (or $NUZKY_DEPS/fixtures),
# and every checkout takes a copy-on-write clone. Models are checked against the SHA-256 the app pins in
# src-tauri/src/jobs.rs. Media are made again when this script, the reel takes or the FFmpeg or espeak-ng version
# change. Otherwise existing files are kept; delete one to create it again.
set -euo pipefail
cd "$(dirname "$0")/.."

out=tmp-test
models=$out/xdg/data/nuzky/models
shared=${NUZKY_DEPS:-$HOME/.cache/nuzky/deps}/fixtures
mkdir -p "$models" "$shared"
# An interrupted run leaves none of its temporary files behind.
trap 'find "$out" "$shared" \( -name ".part-$$-*" -o -name "*.part.$$" \) -delete 2>/dev/null' EXIT
for tool in ffmpeg espeak-ng yt-dlp curl sha256sum; do
  command -v "$tool" >/dev/null || { echo "fixtures: $tool is required; install the gate tools listed in CONTRIBUTING.md" >&2; exit 1; }
done

# A clone shares disk blocks until one side changes; a hard link where the file system cannot clone.
# Placed under a temporary name and renamed, so an interrupted copy is never taken for a whole file and a hard
# link never writes through into the shared copy.
place() {
  local part=$2.part.$$
  mkdir -p "$(dirname "$2")"
  rm -f "$part"
  cp --reflink=always "$1" "$part" 2>/dev/null || ln "$1" "$part" 2>/dev/null || cp "$1" "$part"
  mv -f "$part" "$2"
}

takes=tests/e2e/reel_takes.tsv
key=$({ cat scripts/fixtures.sh "$takes"; ffmpeg -version | head -1; espeak-ng --version; } | sha256sum | cut -c1-16)
made=$shared/media-$key
current=$([ "$(cat "$out/.media-key" 2>/dev/null)" = "$key" ] && echo yes || echo no)
# Writes to a temporary name next to the target, so an interrupted run leaves no half file behind.
media() {
  local file=$out/$1 cached=$made/$1
  shift
  [ "$current" = yes ] && [ -s "$file" ] && return
  if [ -s "$cached" ]; then
    place "$cached" "$file"
    return
  fi
  echo "> $file"
  # Its own name, so two runs in one checkout never write into the same file.
  local part
  part=$(dirname "$file")/.part-$$-$(basename "$file")
  "$@" "$part"
  mv "$part" "$file"
  place "$file" "$cached"
}
ff() { ffmpeg -v error -y "$@"; }

speech="Welcome back to the channel. Today we cut a short video on the laptop. First we import the clips, \
then we remove the pauses and add captions, so everyone can follow along without sound."

say() { espeak-ng -v en-us -s 150 -w "$1" "$speech"; }
media speech.wav say
# Names recognition gets wrong without the user's spellings (tests/e2e/names.py): it hears espeak's "Nuzky" as "husky".
# Two recordings of the same words at two speeds, so the transcript store tells them apart.
names() {
  local dir
  dir=$(mktemp -d)
  espeak-ng -v en-us -s "$1" -w "$dir/speech.wav" "Today I cut the video in Nuzky. Claude Code helped me, and then Codex suggested the b-roll."
  ff -f lavfi -i testsrc2=s=1080x1920:r=30 -i "$dir/speech.wav" -shortest \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k -f mp4 "$2"
  rm -rf "$dir"
}
media names-1.mp4 names 150
media names-2.mp4 names 145
# Czech speech for captions in two languages (tests/e2e/bilingual.py): Whisper makes the Czech captions, the AI panel's
# stand-in agent translates them.
czech_talk() {
  local dir
  dir=$(mktemp -d)
  espeak-ng -v cs -s 140 -w "$dir/speech.wav" "Dneska vám ukážu, jak stříhat video. Nejdřív naimportujeme klipy. Pak přidáme titulky."
  ff -f lavfi -i testsrc2=s=1080x1920:r=30 -i "$dir/speech.wav" -shortest \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k -f mp4 "$1"
  rm -rf "$dir"
}
media czech-talk.mp4 czech_talk
media talk.mp4 ff -f lavfi -i testsrc2=s=1080x1920:r=30 -i "$out/speech.wav" -shortest \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k
media wide.mp4 ff -f lavfi -i testsrc2=s=1920x1080:r=25:d=5 -f lavfi -i sine=frequency=440:duration=5 \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k
media portrait.mp4 ff -f lavfi -i testsrc2=s=1080x1920:r=30:d=6 -f lavfi -i sine=frequency=660:duration=6 \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k
# Phone-like HEVC with a variable frame rate: three of every five 60 fps frames, original timestamps.
media phone_hevc_vfr.mov ff -f lavfi -i testsrc2=s=1920x1080:r=60:d=4 -f lavfi -i sine=frequency=550:duration=4 \
  -vf "select='lt(mod(n\,5)\,3)'" -fps_mode vfr -c:v libx265 -x265-params log-level=error -tag:v hvc1 \
  -pix_fmt yuv420p -c:a aac -b:a 128k
media music.mp3 ff -f lavfi -i "aevalsrc=0.3*sin(2*PI*(330+110*floor(mod(t\,4)))*t):s=44100:d=20" \
  -c:a libmp3lame -b:a 128k
# Ten minutes with a keyframe every ten seconds, for the update download in tests/e2e/updates.py.
media filmstrip-long.mp4 ff -f lavfi -i testsrc=s=1920x1080:r=25:d=600 -c:v libx264 -preset ultrafast \
  -g 250 -pix_fmt yuv420p -an
# An hour of speech-like sound with pauses, for loading the waveform of a long recording (tests/e2e/waveform.py).
media hour.m4a ff -f lavfi \
  -i "aevalsrc=0.5*sin(2*PI*180*t)*(0.55+0.45*sin(2*PI*0.37*t))*gt(sin(2*PI*0.11*t)+0.3\,0):s=48000:c=stereo:d=3600" \
  -c:a aac -b:a 128k

# The Czech talking head of the reel flow, spoken from tests/e2e/reel_takes.tsv: one file per take, each
# phrase followed by its pause. Quiet pink room tone, so pauses are not digital silence, and speech around
# -25 LUFS, so the export has to raise it to the Reels level. A changed list makes the takes again.
# reel_speech <take numbers, separated by spaces> <out.wav>
reel_speech() {
  local numbers=$1 out=$2 dir n=0 inputs=()
  dir=$(mktemp -d)
  while IFS=$'\t' read -r number pause role phrase; do
    [[ " $numbers " == *" $number "* ]] || continue
    if [ "$role" = hesitation ]; then
      # The halves trimmed of espeak's silence where they meet, 90 ms of quiet, 0.26 s of "eee" fading out, 90 ms.
      espeak-ng -v cs -s 150 -w "$dir/a.wav" "${phrase%% eee *}"
      # A schwa, as people hesitate: recognition writes a clear Czech "eee" down as the word "je".
      espeak-ng -v en-us -s 150 -w "$dir/e.wav" "[[@@@]]"
      espeak-ng -v cs -s 150 -w "$dir/b.wav" "${phrase#* eee }"
      ff -i "$dir/a.wav" -i "$dir/e.wav" -i "$dir/b.wav" -filter_complex \
        "[0]aresample=48000,areverse,silenceremove=start_periods=1:start_threshold=-50dB,areverse[a];
         [1]aresample=48000,silenceremove=start_periods=1:start_threshold=-50dB,atrim=duration=0.26,afade=t=out:st=0.2:d=0.06,adelay=90,apad=pad_dur=0.09[e];
         [2]aresample=48000,silenceremove=start_periods=1:start_threshold=-50dB[b];[a][e][b]concat=n=3:v=0:a=1" "$dir/$n.wav"
    else
      espeak-ng -v cs -s 150 -w "$dir/$n.wav" "$phrase"
    fi
    ff -i "$dir/$n.wav" -af "aresample=48000,apad=pad_dur=$pause" -ac 1 "$dir/p$n.wav"
    inputs+=(-i "$dir/p$n.wav")
    n=$((n + 1))
  done < <(grep -v '^#' "$takes")
  ff "${inputs[@]}" -filter_complex "concat=n=$n:v=0:a=1,volume=-5dB" "$out"
  rm -rf "$dir"
}
reel_take() {
  local take=$1 colour=$2 out=$3 dir seconds
  dir=$(mktemp -d)
  reel_speech "$take" "$dir/speech.wav"
  seconds=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$dir/speech.wav")
  ff -i "$dir/speech.wav" -f lavfi -i "anoisesrc=color=pink:amplitude=0.004:seed=$take:sample_rate=48000:duration=$seconds" \
    -f lavfi -i "color=c=$colour:s=1080x1920:r=30:d=$seconds,noise=alls=10:allf=u" \
    -filter_complex "[0:a][1:a]amix=inputs=2:normalize=0,aformat=channel_layouts=mono[a]" -map 2:v -map "[a]" \
    -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k -ar 48000 -shortest "$out"
  rm -rf "$dir"
}
media reel-1.mp4 reel_take 1 0x2b3a4a
media reel-2.mp4 reel_take 2 0x3a2b4a
media reel-3.mp4 reel_take 3 0x2b4a3a
# A new user's first reel (tests/e2e/first_reel.py): the first two takes and the fourth in one recording, stored
# as an iPhone stores a portrait video. HEVC at 30 fps, the picture on its side at 1920x1080 and a display matrix that
# turns it upright to 1080x1920. A yellow square marks the top-left corner of the upright picture, above the
# Reels safe area.
first_reel() {
  local dir seconds
  dir=$(mktemp -d)
  # Take 3 is left out: in one recording, recognition hears its opening "Prostě" as "Proske".
  reel_speech "1 2 4" "$dir/speech.wav"
  seconds=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$dir/speech.wav")
  ff -i "$dir/speech.wav" -f lavfi -i "anoisesrc=color=pink:amplitude=0.004:seed=4:sample_rate=48000:duration=$seconds" \
    -f lavfi -i "color=c=0x2b3a4a:s=1080x1920:r=30:d=$seconds,noise=alls=10:allf=u,drawbox=x=40:y=40:w=160:h=160:color=0xf0c81e:t=fill,transpose=2" \
    -filter_complex "[0:a][1:a]amix=inputs=2:normalize=0,aformat=channel_layouts=mono[a]" -map 2:v -map "[a]" \
    -c:v libx265 -preset veryfast -x265-params log-level=error -tag:v hvc1 -pix_fmt yuv420p -c:a aac -b:a 128k -ar 48000 \
    -shortest "$dir/sideways.mov"
  ff -display_rotation:v:0 -90 -i "$dir/sideways.mov" -c copy "$1"
  rm -rf "$dir"
}
media first-reel.mov first_reel

# A talking head in a noisy room for the voice flow: four phrases with a second of pause after each, pink
# room noise around -40 dBFS and 50 Hz mains hum around -30 dBFS under them, the sound Clean voice is for.
noisy_talk() {
  local out=$1 dir n=0 inputs=() seconds
  dir=$(mktemp -d)
  for phrase in "Hello and welcome back to the channel." "The air conditioning in this room is really loud." \
    "Listen to the hum under my voice." "Clean voice should take most of it away."; do
    espeak-ng -v en-us -s 150 -w "$dir/$n.wav" "$phrase"
    ff -i "$dir/$n.wav" -af "aresample=48000,apad=pad_dur=1" -ac 1 "$dir/p$n.wav"
    inputs+=(-i "$dir/p$n.wav")
    n=$((n + 1))
  done
  ff "${inputs[@]}" -filter_complex "concat=n=$n:v=0:a=1,adelay=1000,volume=-6dB" "$dir/speech.wav"
  seconds=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$dir/speech.wav")
  ff -i "$dir/speech.wav" -f lavfi -i "anoisesrc=color=pink:amplitude=0.05:seed=11:sample_rate=48000:duration=$seconds" \
    -f lavfi -i "sine=frequency=50:sample_rate=48000:duration=$seconds" \
    -f lavfi -i "color=c=0x3a3a2b:s=1080x1920:r=30:d=$seconds,noise=alls=10:allf=u" \
    -filter_complex "[2:a]volume=-9dB[h];[0:a][1:a][h]amix=inputs=3:normalize=0,aformat=channel_layouts=mono[a]" \
    -map 3:v -map "[a]" -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 128k -ar 48000 -shortest "$out"
  rm -rf "$dir"
}
media voice.mp4 noisy_talk

# A talking head in an empty room for the room flow: six phrases with a pause after each, the third and fourth 12 dB
# quieter, as when the speaker turns away from the phone, in a room whose diffuse reverb is as loud as the direct
# sound and falls by 60 dB in 0.7 s. The flow reads where each phrase ends from the speech without the room.
room_speech() {
  local out=$1 dir n=0 inputs=() levels=(0 0 -12 -12 0 0)
  dir=$(mktemp -d)
  for phrase in "Welcome back to my kitchen." "The room is empty today and it rings." "Now I turn away from the phone." \
    "So my voice gets much quieter." "And now I am back at the phone." "Reduce echo should make me sound close."; do
    espeak-ng -v en-us -s 150 -w "$dir/$n.wav" "$phrase"
    ff -i "$dir/$n.wav" -af "aresample=48000,volume=${levels[n]}dB,apad=pad_dur=1.2" -ac 1 "$dir/p$n.wav"
    inputs+=(-i "$dir/p$n.wav")
    n=$((n + 1))
  done
  ff "${inputs[@]}" -filter_complex "concat=n=$n:v=0:a=1,adelay=500,volume=-8dB" -c:a pcm_f32le "$out"
  rm -rf "$dir"
}
media room-dry.wav room_speech
echoey_talk() {
  local out=$1 dir seconds
  dir=$(mktemp -d)
  room_speech "$dir/speech.wav"
  ff -f lavfi -i "aevalsrc='eq(n,0)+gt(n,240)*0.035*(2*random(0)-1)*exp(-9.86*t)':s=48000:d=0.8" "$dir/room.wav"
  seconds=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$dir/speech.wav")
  ff -i "$dir/speech.wav" -i "$dir/room.wav" -f lavfi -i "color=c=0x2b3a3a:s=1080x1920:r=30:d=$seconds,noise=alls=10:allf=u" \
    -filter_complex "[0:a][1:a]afir=irnorm=-1:gtype=none,aformat=channel_layouts=mono[a]" \
    -map 2:v -map "[a]" -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 192k -ar 48000 -shortest "$out"
  rm -rf "$dir"
}
media room.mp4 echoey_talk

# Compares digests directly: macOS ships a BSD sha256sum without GNU's --check from stdin.
sha256_is() { [ "$(sha256sum "$1" | cut -d' ' -f1)" = "$2" ]; }
# Every download is kept once per machine under its SHA-256, so a new checkout clones the gigabytes of models
# instead of fetching them again. fetch <file> <sha256> <curl arguments ending with the URL>
fetch() {
  local file=$1 sha=$2 stored=$shared/$2
  shift 2
  if ! { [ -f "$stored" ] && sha256_is "$stored" "$sha"; }; then
    local part
    part=$(mktemp "$stored.part.XXXXXX")
    curl --fail --location --silent --show-error --output "$part" "$@"
    sha256_is "$part" "$sha" || { rm -f "$part"; echo "fixtures: $file does not match its SHA-256" >&2; exit 1; }
    mv "$part" "$stored"
  fi
  place "$stored" "$file"
}
model() {
  local file=$models/$1 sha=$2 url=$3
  if [ -f "$file" ] && sha256_is "$file" "$sha"; then return; fi
  echo "> $file"
  fetch "$file" "$sha" "$url"
}
model ggml-small.bin 1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin
# The model the app picks for Czech when it is installed; the reel flow recognises Czech with it.
model ggml-large-v3-turbo-q5_0.bin 394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2 \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin
model ggml-silero-v5.1.2.bin 29940d98d42b91fbd05ce489f3ecf7c72f0a42f027e4875919a28fb4c04ea2cf \
  https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v5.1.2.bin
# The word timing models the app downloads for Czech and English transcripts (crates/analysis/src/align.rs).
model wav2vec2-xls-r-300m-cs-250-q8_0.gguf bde0e0d90ae14c60ffea627ccdd7ba263ea6d4a3d27882476fce32a257914eb8 \
  https://huggingface.co/cstr/wav2vec2-xls-r-300m-cs-250-GGUF/resolve/a264af811793d1f32a6ff3ce7de7ad9b2dcfdd40/wav2vec2-xls-r-300m-cs-250-q8_0.gguf
model wav2vec2-base-960h.gguf 298d900e715936118c1476a5b246ceda08c1942411d350f38ccb02da1eac3cf7 \
  https://huggingface.co/cstr/wav2vec2-base-960h-GGUF/resolve/7c025ea07cffc65b211b360e5865dfe59df7e8af/wav2vec2-base-960h.gguf
# The face and subject models of cover frames and masks, pinned like the app pins them (crates/vision/src/models.rs).
model yunet-2026may.onnx ebafce4e3c118d6554634be5c27ab333b4c047a9a8c3faf1d7cf93101c22f0f0 \
  https://media.githubusercontent.com/media/opencv/opencv_zoo/26cc381e4d2594bb9f47a26eb8fd96c94a13660d/models/face_detection_yunet/face_detection_yunet_2026may.onnx
vision_models=https://raw.githubusercontent.com/tomasmach/nuzky-models/a4f7e3c99e0b1b971d69595a1c3efb64fbc18730
model face-landmarks-v2.onnx 6fc4bae7e3e2c5c0870e8d1b764839c7dcefee7e96c874b454da8be514e19f47 \
  $vision_models/face-landmarks-v2.onnx
model face-blendshapes-v2.onnx 74029fcef4076695dd1129d9c45a3d766532745868bd1eb3cc1deff87e7d6d66 \
  $vision_models/face-blendshapes-v2.onnx
model selfie-segmenter.onnx 7759b1df460279b03bb39813ee1cec7bc3a1a4be38006e98ddd48294c92bd9f4 \
  $vision_models/selfie-segmenter.onnx
model rvm-mobilenetv3.onnx 88d4531297118f595bf2fd60f6f566aec2e559393802d1f436c380f0cbbd2828 \
  https://github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/rvm_mobilenetv3_fp32.onnx
model birefnet-lite.onnx 8fd304fd859a8dc999a4a93f1fb58f4c9a6bf575de64d95c2a78027e7964d7be \
  https://github.com/tomasmach/nuzky-models/releases/download/birefnet-lite-1/birefnet-lite.onnx
# The object model of cut out objects, pinned the same way.
object_models=https://huggingface.co/clickup/edgetam-video-onnx/resolve/f469adda8846e60f50e030c6860667d38464bbc8
model edgetam-vision-encoder.onnx 57fe1a2b3d500813fe4987c4209b856920f187ab0b7723d81586b607ea2cffc1 \
  $object_models/vision_encoder.onnx
model edgetam-mask-decoder.onnx 9fb0ecbc5d2183a3b4397dfa6de26fc4902136cc260ad15fe62016de1eb259f7 \
  $object_models/mask_decoder_tokens.onnx
model edgetam-memory-attention.onnx 6477d775639905945949508c08a2c652d01e5933c0eb00a02225ae5f6aa1602c \
  $object_models/memory_attention.onnx
model edgetam-memory-encoder.onnx 035b30f8fb1f7c99211ada6eb9d72f0819de819ef94310b14e8147dc97f120ec \
  $object_models/memory_encoder.onnx
# The model of Enhance (tests/e2e/enhance.py), pinned like the app pins it.
model 2x-nomosuni-compact-multijpg.safetensors ea51bc7aa05c801e42c85aa84007b8bb1dcd3f11d85d5979b26b29e4c8610401 \
  https://huggingface.co/Phips/2xNomosUni_compact_multijpg/resolve/4774921957bcbd222e7e4861728b02ebb3502c31/2xNomosUni_compact_multijpg.safetensors
model 2x-nomosuni-compact-otf-medium.safetensors 4082ee58d31c565e5790984cede8f896873de30db15f4418caab6b7a411fd537 \
  https://huggingface.co/Phips/2xNomosUni_compact_otf_medium/resolve/3241c877a6e09036f9e466c840822bb066f11c44/2xNomosUni_compact_otf_medium.safetensors
# The scene model agents describe clips and follow what words name with, pinned like the app pins it.
# The model of Split voice and background (tests/e2e/split_sound.py).
separation=https://huggingface.co/musetric/mel-band-roformer-duality-student-onnx/resolve/741b477ba585290d0a5ca6310ad44230be544c62
model duality_student_core_t1100.onnx 0198c50e408bf040522aa1b12042628e3218c61c958f06fdc9bb1aad9465a594 \
  $separation/duality_student_core_t1100.onnx
model duality_student_core_t1100.onnx.data d7bea7fae93748cbc210208b8b9728dc274e1cc9e0bdad852ad08294ee1c335b \
  $separation/duality_student_core_t1100.onnx.data
# The voice Heart of Read aloud (tests/e2e/read_aloud.py).
kokoro=https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29
model kokoro-82m-v1.0-uint8f16.onnx 191cab6b6d0a8d12801a3f8d28ee4429d81200b627d17cd08f9976db65630e2c \
  $kokoro/onnx/model_uint8f16.onnx
model voice-en-heart.bin d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b \
  $kokoro/voices/af_heart.bin
florence=https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f
model florence-2-base-ft-vision-int8.onnx d7876c1ab0f7ec11998942ca189e99a775c5a4a912b813c7745d0f6fa9343487 \
  $florence/onnx/vision_encoder_int8.onnx
model florence-2-base-ft-embed-int8.onnx 6b2258db1c8ee9b160576ccde3cd3814d83a2edaed0dd1c6ca9ff3c38fa62214 \
  $florence/onnx/embed_tokens_int8.onnx
model florence-2-base-ft-encoder-int8.onnx f4ad7a68f1fb875d3bcf735ea14a7021b7ba7e83baf7cf10289881b4ed6d9b85 \
  $florence/onnx/encoder_model_int8.onnx
model florence-2-base-ft-decoder-int8.onnx f22f52f980c33df0efa15932c2f3db6d9d3595ce6387eca938b8cfe23dc4c641 \
  $florence/onnx/decoder_model_merged_int8.onnx
model florence-2-base-ft-tokenizer.json d69dcdb2323e124ac4f800cb9863ddccea0d7bb11e16125e8df3bd60f2f8aeac \
  $florence/tokenizer.json

# Real Czech connected speech for the word timing test (crates/analysis/tests/analysis/alignment.rs): 25 s of chapter 2
# of Krysař by Viktor Dyk, read for LibriVox and released into the public domain. Its word boundaries were
# checked by hand in crates/analysis/tests/data/krysar-cs-boundaries.tsv; the cut must stay exactly this one.
krysar() {
  local mp3=$out/.krysar-02.mp3 sha=2ed724c0d782029b4b5219fd86c52682ac33acda1ca6dda3f0ebb8a95f88659b
  if ! { [ -f "$mp3" ] && sha256_is "$mp3" "$sha"; }; then
    fetch "$mp3" "$sha" https://archive.org/download/krysar_2007_librivox/krysar_02_dyk_64kb.mp3
  fi
  ff -ss 97.5 -t 25.1 -i "$mp3" -ac 1 -c:a pcm_s16le -f wav "$1"
}
media krysar-cs.wav krysar

# A real face for thumbnail frame choice and person masking (crates/vision/tests): the first 10 MiB (13 s) of a
# NASA live interview with astronaut Jeanette Epps, 4 October 2019, a US government work in the public domain
# (https://images.nasa.gov/details/iss061m2627771232_Live_Interviews_Jeanette_Epps_191004). The S3 object is
# versioned and has not changed since 2019, so the byte range is pinned like a whole file. Each still is a 9:16
# crop below the black top rows, scaled to 1080x1920: at 8.992 s she looks into the camera, at 9.159 s both eyes
# are shut mid-blink. Every -ss sits half a 59.94 fps frame before its frame. The outline of the person in
# face-open.png, crates/vision/tests/data/face-open-person.json, was drawn by hand on this exact crop.
epps_mp4() {
  local mp4=$out/.epps-2019-10-04.mp4 sha=0ceeb3bc5a834bbbc470b876ef959cf364da57d36a34b2b288704914202af105
  local id=iss061m2627771232_Live_Interviews_Jeanette_Epps_191004
  if ! { [ -f "$mp4" ] && sha256_is "$mp4" "$sha"; }; then
    fetch "$mp4" "$sha" --range 0-10485759 --max-filesize 10485760 "https://images-assets.nasa.gov/video/$id/$id~large.mp4"
  fi
  echo "$mp4"
}
epps() {
  ff -ss "$1" -i "$(epps_mp4)" -frames:v 1 -vf "crop=396:704:447:8,scale=1080:1920:flags=lanczos,format=rgb24" "$2"
}
media face-open.png epps 8.984
media face-blink.png epps 9.151
# A phone talking head for clip backgrounds (tests/e2e/background.py): 8 s of the same interview in the same 9:16
# crop at 30 fps, stored sideways in HEVC with a display rotation, as phones record portrait video.
talking_head() {
  local dir
  dir=$(mktemp -d)
  ff -ss 3 -t 8 -i "$(epps_mp4)" -an -vf "crop=396:704:447:8,scale=1080:1920:flags=lanczos,fps=30,transpose=2" \
    -c:v libx265 -preset veryfast -x265-params log-level=error:crf=18 -tag:v hvc1 -pix_fmt yuv420p "$dir/sideways.mov"
  ff -display_rotation:v:0 -90 -i "$dir/sideways.mov" -c copy "$1"
  rm -rf "$dir"
}
media talking-head.mov talking_head
# The same interview as a selfie held close (crates/vision/tests, tests/e2e/covered_faces.py): 6 s cropped tighter, so
# her mouth sits where captions start, a bit below the middle of the 1080x1920 frame.
close_head() {
  ff -ss 3 -t 6 -i "$(epps_mp4)" -an -vf "crop=252:448:519:8,scale=1080:1920:flags=lanczos,fps=30" \
    -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$1"
}
media close-head.mp4 close_head
# The same interview filmed wide, for reframing to 9:16 (crates/vision/src/reframe.rs, tests/e2e/reframe.py): 10 s
# at 1920x1080 and 30 fps, slid so her face sits a third of the way across for 5 s, crosses to two thirds in the
# next second and stays there.
wide_head() {
  ff -ss 1 -t 10 -i "$(epps_mp4)" -an \
    -vf "scale=1920:1080:flags=lanczos,crop=1280:720:x='541-426*clip(t-5\,0\,1)':y=120,scale=1920:1080:flags=lanczos,fps=30" \
    -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p "$1"
}
media wide-head.mp4 wide_head
# The same wide interview letterboxed as a film is, with a hard cut (crates/vision/src/reframe.rs): 8 s at 1920x1080
# and 30 fps whose picture is 804 rows tall between black bars, her face a third of the way across for 4 s, then
# mirrored, at two thirds.
wide_cut() {
  local shot="scale=1920:1080:flags=lanczos,crop=1280:720:x=541:y=120,scale=1920:1080:flags=lanczos,crop=1920:804:0:0"
  ff -ss 1 -t 4 -i "$(epps_mp4)" -ss 1 -t 4 -i "$(epps_mp4)" -an \
    -filter_complex "[0:v]$shot,fps=30[a];[1:v]$shot,hflip,fps=30[b];[a][b]concat=n=2:v=1:a=0,pad=1920:1080:0:138:black,format=yuv420p" \
    -c:v libx264 -preset veryfast -crf 20 -r 30 -force_key_frames 0,4 "$1"
}
media wide-cut.mp4 wide_cut
# Twelve seconds at 30 fps in 3 s segments the tests rely on: [0,3) open eyes under a strong blur, [3,6) the
# blink, [6,12) sharp open eyes (two segments of identical frames). A keyframe starts every segment.
face_thumb() {
  ff -loop 1 -framerate 30 -t 3 -i "$out/face-open.png" -loop 1 -framerate 30 -t 3 -i "$out/face-blink.png" \
    -loop 1 -framerate 30 -t 6 -i "$out/face-open.png" \
    -filter_complex "[0:v]gblur=sigma=8[blur];[blur][1:v][2:v]concat=n=3:v=1:a=0,format=yuv420p" \
    -c:v libx264 -preset veryfast -crf 18 -r 30 -force_key_frames 0,3,6,9 -an "$1"
}
media face-thumb.mp4 face_thumb
echo "$key" >"$out/.media-key"
