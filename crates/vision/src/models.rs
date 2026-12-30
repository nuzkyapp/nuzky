//! The ONNX models, where they come from and how to tell they are installed. Downloading them is
//! the caller's job (`nuzky_mcp::model_download` checks size and SHA-256), so this crate never
//! touches the network.
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Model {
    /// File name in the models directory.
    pub file: &'static str,
    /// What it does, for progress and messages.
    pub label: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

impl Model {
    pub fn path(&self, dir: &Path) -> PathBuf {
        dir.join(self.file)
    }

    /// Installed means present with the expected size; the download checked its SHA-256.
    pub fn installed(&self, dir: &Path) -> bool {
        std::fs::metadata(self.path(dir)).is_ok_and(|file| file.is_file() && file.len() == self.size)
    }
}

// Sizes and SHA-256 checked 2026-10-09 against the pinned commits below. Licences: docs/BUILDING.md.

/// YuNet face detector, MIT, OpenCV Zoo. The 2026may export takes any input size.
pub const YUNET: Model = Model {
    file: "yunet-2026may.onnx",
    label: "face detector",
    url: "https://media.githubusercontent.com/media/opencv/opencv_zoo/26cc381e4d2594bb9f47a26eb8fd96c94a13660d/models/face_detection_yunet/face_detection_yunet_2026may.onnx",
    size: 229_738,
    sha256: "ebafce4e3c118d6554634be5c27ab333b4c047a9a8c3faf1d7cf93101c22f0f0",
};

/// MediaPipe Face Mesh V2, Apache-2.0, converted from TFLite by scripts/convert-mediapipe.py and
/// published with its licence and notice at github.com/tomasmach/nuzky-models.
pub const FACE_MESH: Model = Model {
    file: "face-landmarks-v2.onnx",
    label: "face landmarks",
    url: "https://raw.githubusercontent.com/tomasmach/nuzky-models/a4f7e3c99e0b1b971d69595a1c3efb64fbc18730/face-landmarks-v2.onnx",
    size: 4_831_591,
    sha256: "6fc4bae7e3e2c5c0870e8d1b764839c7dcefee7e96c874b454da8be514e19f47",
};

/// MediaPipe Blendshape V2, Apache-2.0, converted from TFLite by scripts/convert-mediapipe.py.
pub const BLENDSHAPES: Model = Model {
    file: "face-blendshapes-v2.onnx",
    label: "face expressions",
    url: "https://raw.githubusercontent.com/tomasmach/nuzky-models/a4f7e3c99e0b1b971d69595a1c3efb64fbc18730/face-blendshapes-v2.onnx",
    size: 1_822_957,
    sha256: "74029fcef4076695dd1129d9c45a3d766532745868bd1eb3cc1deff87e7d6d66",
};

/// MediaPipe Selfie Segmenter, Apache-2.0, converted from TFLite by scripts/convert-mediapipe.py.
pub const SELFIE: Model = Model {
    file: "selfie-segmenter.onnx",
    label: "person finder",
    url: "https://raw.githubusercontent.com/tomasmach/nuzky-models/a4f7e3c99e0b1b971d69595a1c3efb64fbc18730/selfie-segmenter.onnx",
    size: 445_668,
    sha256: "7759b1df460279b03bb39813ee1cec7bc3a1a4be38006e98ddd48294c92bd9f4",
};

/// Robust Video Matting with MobileNetV3, GPL-3.0, as its authors exported it to ONNX at release v1.0.0.
pub const MATTING: Model = Model {
    file: "rvm-mobilenetv3.onnx",
    label: "person outline",
    url: "https://github.com/PeterL1n/RobustVideoMatting/releases/download/v1.0.0/rvm_mobilenetv3_fp32.onnx",
    size: 14_975_696,
    sha256: "88d4531297118f595bf2fd60f6f566aec2e559393802d1f436c380f0cbbd2828",
};

/// RF-DETR-Seg Nano, Apache-2.0, Roboflow, quantised to 8 bits by Younicorn: finds people and everyday things.
pub const PEOPLE: Model = Model {
    file: "rf-detr-seg-nano-int8.onnx",
    label: "person recogniser",
    url: "https://huggingface.co/Younicorn/rf-detr-seg-nano-ONNX/resolve/23de68c72e31ae35373be9a4f5b582a03097c987/onnx/model_int8.onnx",
    size: 38_429_802,
    sha256: "fcfc08a52ada899fa3af735fc8f7855e1655b93442e1e36a77e72dbc95e2f657",
};

/// BiRefNet_lite, MIT, exported by scripts/convert-birefnet.py with native `DeformConv`: the
/// onnx-community export needed 6-7 GB and 7 s a frame, this one about 2 GB and 2 s. Too large for
/// a file in git, so it is a release asset of the models repository.
pub const BIREFNET: Model = Model {
    file: "birefnet-lite.onnx",
    label: "subject mask",
    url: "https://github.com/tomasmach/nuzky-models/releases/download/birefnet-lite-1/birefnet-lite.onnx",
    size: 188_145_755,
    sha256: "8fd304fd859a8dc999a4a93f1fb58f4c9a6bf575de64d95c2a78027e7964d7be",
};

// Florence-2 base, fine-tuned (MIT, Microsoft), as onnx-community exported it to ONNX and quantised it to 8 bits: its
// picture encoder, token embeddings, text encoder and decoder, and the tokenizer that names its words.

pub const FLORENCE_VISION: Model = Model {
    file: "florence-2-base-ft-vision-int8.onnx",
    label: "scene model, picture part",
    url: "https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f/onnx/vision_encoder_int8.onnx",
    size: 93_746_478,
    sha256: "d7876c1ab0f7ec11998942ca189e99a775c5a4a912b813c7745d0f6fa9343487",
};

pub const FLORENCE_EMBED: Model = Model {
    file: "florence-2-base-ft-embed-int8.onnx",
    label: "scene model, word part",
    url: "https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f/onnx/embed_tokens_int8.onnx",
    size: 39_390_433,
    sha256: "6b2258db1c8ee9b160576ccde3cd3814d83a2edaed0dd1c6ca9ff3c38fa62214",
};

pub const FLORENCE_ENCODER: Model = Model {
    file: "florence-2-base-ft-encoder-int8.onnx",
    label: "scene model, reading part",
    url: "https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f/onnx/encoder_model_int8.onnx",
    size: 43_651_493,
    sha256: "f4ad7a68f1fb875d3bcf735ea14a7021b7ba7e83baf7cf10289881b4ed6d9b85",
};

pub const FLORENCE_DECODER: Model = Model {
    file: "florence-2-base-ft-decoder-int8.onnx",
    label: "scene model, writing part",
    url: "https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f/onnx/decoder_model_merged_int8.onnx",
    size: 98_177_697,
    sha256: "f22f52f980c33df0efa15932c2f3db6d9d3595ce6387eca938b8cfe23dc4c641",
};

pub const FLORENCE_TOKENIZER: Model = Model {
    file: "florence-2-base-ft-tokenizer.json",
    label: "scene model, vocabulary",
    url: "https://huggingface.co/onnx-community/Florence-2-base-ft/resolve/e88a44eaf3791a35eae0c5a47b3dbcd36e67eb6f/tokenizer.json",
    size: 2_297_961,
    sha256: "d69dcdb2323e124ac4f800cb9863ddccea0d7bb11e16125e8df3bd60f2f8aeac",
};

/// What describing a clip and following what words name read. Not part of `ALL`: Get set up offers the face and
/// person models, and an agent asks for this one when it first needs it.
pub const SCENE: &[Model] = &[FLORENCE_VISION, FLORENCE_EMBED, FLORENCE_ENCODER, FLORENCE_DECODER, FLORENCE_TOKENIZER];

// A Mel-Band RoFormer that finds the voice in a recording, distilled by musetric from Aname's Duality model on openly
// licensed songs; Apache-2.0. The graph names the file of its weights, so both keep their names.

pub const SEPARATOR: Model = Model {
    file: "duality_student_core_t1100.onnx",
    label: "voice separation model",
    url: "https://huggingface.co/musetric/mel-band-roformer-duality-student-onnx/resolve/741b477ba585290d0a5ca6310ad44230be544c62/duality_student_core_t1100.onnx",
    size: 5_539_495,
    sha256: "0198c50e408bf040522aa1b12042628e3218c61c958f06fdc9bb1aad9465a594",
};

pub const SEPARATOR_WEIGHTS: Model = Model {
    file: "duality_student_core_t1100.onnx.data",
    label: "weights of the voice separation model",
    url: "https://huggingface.co/musetric/mel-band-roformer-duality-student-onnx/resolve/741b477ba585290d0a5ca6310ad44230be544c62/duality_student_core_t1100.onnx.data",
    size: 213_244_940,
    sha256: "d7bea7fae93748cbc210208b8b9728dc274e1cc9e0bdad852ad08294ee1c335b",
};

/// What splitting sound into voice and background reads. Not part of `ALL`, as `SCENE` is not.
pub const SEPARATION: &[Model] = &[SEPARATOR, SEPARATOR_WEIGHTS];

// Two enlarging networks by Philip Hofmann, CC-BY-4.0 as his model cards say of the weights themselves: one that stays
// with the picture and one that also takes blur and compression out. They are mixed (`crate::enhance`). Real-ESRGAN's own
// weights are not used: its authors have not said whether the licence of their code covers them.

pub const ENLARGER: Model = Model {
    file: "2x-nomosuni-compact-multijpg.safetensors",
    label: "enhancing model",
    url: "https://huggingface.co/Phips/2xNomosUni_compact_multijpg/resolve/4774921957bcbd222e7e4861728b02ebb3502c31/2xNomosUni_compact_multijpg.safetensors",
    size: 1_205_456,
    sha256: "ea51bc7aa05c801e42c85aa84007b8bb1dcd3f11d85d5979b26b29e4c8610401",
};

pub const RESTORER: Model = Model {
    file: "2x-nomosuni-compact-otf-medium.safetensors",
    label: "enhancing model for old footage",
    url: "https://huggingface.co/Phips/2xNomosUni_compact_otf_medium/resolve/3241c877a6e09036f9e466c840822bb066f11c44/2xNomosUni_compact_otf_medium.safetensors",
    size: 2_406_816,
    sha256: "4082ee58d31c565e5790984cede8f896873de30db15f4418caab6b7a411fd537",
};

/// What enhancing a clip reads. Not part of `ALL`, as `SCENE` is not.
pub const ENHANCE: &[Model] = &[ENLARGER, RESTORER, YUNET];

// EdgeTAM, which follows a marked object through a video (Apache-2.0, Meta, code and weights), as jax-image-tools at the
// Jackson Laboratory exported it to ONNX and ClickUp keeps it with a decoder that answers all its outlines.

pub const OBJECT_ENCODER: Model = Model {
    file: "edgetam-vision-encoder.onnx",
    label: "object model, picture part",
    url: "https://huggingface.co/clickup/edgetam-video-onnx/resolve/f469adda8846e60f50e030c6860667d38464bbc8/vision_encoder.onnx",
    size: 19_826_101,
    sha256: "57fe1a2b3d500813fe4987c4209b856920f187ab0b7723d81586b607ea2cffc1",
};

pub const OBJECT_DECODER: Model = Model {
    file: "edgetam-mask-decoder.onnx",
    label: "object model, outline part",
    url: "https://huggingface.co/clickup/edgetam-video-onnx/resolve/f469adda8846e60f50e030c6860667d38464bbc8/mask_decoder_tokens.onnx",
    size: 21_940_882,
    sha256: "9fb0ecbc5d2183a3b4397dfa6de26fc4902136cc260ad15fe62016de1eb259f7",
};

pub const OBJECT_ATTENTION: Model = Model {
    file: "edgetam-memory-attention.onnx",
    label: "object model, recalling part",
    url: "https://huggingface.co/clickup/edgetam-video-onnx/resolve/f469adda8846e60f50e030c6860667d38464bbc8/memory_attention.onnx",
    size: 20_914_958,
    sha256: "6477d775639905945949508c08a2c652d01e5933c0eb00a02225ae5f6aa1602c",
};

pub const OBJECT_MEMORY: Model = Model {
    file: "edgetam-memory-encoder.onnx",
    label: "object model, remembering part",
    url: "https://huggingface.co/clickup/edgetam-video-onnx/resolve/f469adda8846e60f50e030c6860667d38464bbc8/memory_encoder.onnx",
    size: 6_692_568,
    sha256: "035b30f8fb1f7c99211ada6eb9d72f0819de819ef94310b14e8147dc97f120ec",
};

/// What cutting a marked object out of a clip reads. Not part of `ALL`, as `SCENE` is not.
pub const OBJECT: &[Model] = &[OBJECT_ENCODER, OBJECT_DECODER, OBJECT_ATTENTION, OBJECT_MEMORY];

/// What choosing thumbnail frames reads.
pub const FRAMES: &[Model] = &[YUNET, FACE_MESH, BLENDSHAPES, SELFIE];
/// What cutting the person out of every frame for a clip's background reads.
pub const BACKGROUND: &[Model] = &[MATTING, PEOPLE];
/// What putting the person of the footage, with what they hold, into a 3D scene reads.
pub const PERSON: &[Model] = &[MATTING, PEOPLE, YUNET, BIREFNET];
/// What measuring the eyes for a clip's eye contact and foreseeing how a cut looks read.
pub const EYES: &[Model] = &[YUNET, FACE_MESH];
/// What following a face to reframe clips reads.
pub const REFRAME: &[Model] = &[YUNET];
/// What masking the subject reads.
pub const MASK: &[Model] = &[YUNET, BIREFNET];
pub const ALL: &[Model] = &[YUNET, FACE_MESH, BLENDSHAPES, SELFIE, BIREFNET];

pub fn missing(models: &[Model], dir: &Path) -> Vec<Model> {
    models.iter().filter(|model| !model.installed(dir)).copied().collect()
}

/// Fails with `VISION_UNAVAILABLE` when ONNX Runtime cannot load, so nobody downloads models that
/// could not run, then with `MODEL_MISSING` naming what is not installed; nothing here downloads.
pub fn require(models: &[Model], dir: &Path) -> Result<()> {
    crate::runtime::require()?;
    let missing = missing(models, dir);
    if !missing.is_empty() {
        let names: Vec<_> = missing.iter().map(|m| format!("{} ({})", m.label, m.file)).collect();
        let mb = missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000);
        if missing.contains(&crate::speak::MING) {
            bail!(
                "MODEL_MISSING: the model a voice of the person's own speaks with is not downloaded, and only they decide whether to: {mb} MB, in Nuzky's Voiceover › Read aloud or with `nuzky voices download own`. Tools never download it."
            );
        }
        let part_of = || crate::speak::VOICES.iter().find(|v| missing.iter().all(|m| v.models().contains(m)));
        if let Some(voice) = crate::speak::voice_of(models).or_else(part_of) {
            if voice.optional {
                bail!(
                    "MODEL_MISSING: the voice {} is not downloaded, and only the user decides whether to: {mb} MB, in Nuzky's Voiceover › Read aloud or with `nuzky voices download {}`. Tools never download it.",
                    voice.name,
                    voice.id
                );
            }
            bail!(
                "MODEL_MISSING: the voice {} is not downloaded. Get it ({mb} MB) with `nuzky voices download {}`; tools never download models.",
                voice.name,
                voice.id
            );
        }
        let command = if missing.iter().all(|m| SCENE.contains(m)) {
            "nuzky vision-models scene"
        } else if missing.iter().all(|m| SEPARATION.contains(m)) {
            "nuzky vision-models separation"
        } else if missing.iter().all(|m| OBJECT.contains(m)) {
            "nuzky vision-models object"
        } else if missing.contains(&ENLARGER) || missing.contains(&RESTORER) {
            "nuzky vision-models enhance"
        } else {
            "nuzky vision-models"
        };
        bail!(
            "MODEL_MISSING: {} not installed in {}. Install them ({mb} MB) with `{command}`; tools never download models.",
            names.join(", "),
            dir.display()
        );
    }
    Ok(())
}
