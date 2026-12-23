use crate::models::Model;

/// A voice text can be read aloud with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    /// Kept in projects with the text it read.
    pub id: &'static str,
    pub name: &'static str,
    /// ISO code of the language it speaks.
    pub language: &'static str,
    /// The language and accent as people read them.
    pub speaks: &'static str,
    /// eSpeak NG's name of that language.
    pub reads: &'static str,
    /// Its style vectors, one for each length of what it says.
    pub style: Model,
}

impl Voice {
    /// The files it needs.
    pub fn models(&self) -> [Model; 2] {
        [KOKORO, self.style]
    }
}

/// What a voice says to be heard before there is a text.
pub const SAMPLE: &str = "Hi there. This is how I would sound in your video.";

// Sizes and SHA-256 checked 2026-12-23 against the pinned commits below. Licences: docs/BUILDING.md.

/// Kokoro v1.0 with 82 million parameters, Apache-2.0, its weights in 8 and 16 bits, exported with the length of every phoneme.
/// The smaller 8-bit exports run on one core in ONNX Runtime 1.28 and took three times as long on an M4 Pro.
pub const KOKORO: Model = Model {
    file: "kokoro-82m-v1.0-uint8f16.onnx",
    label: "voice model",
    url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/onnx/model_uint8f16.onnx",
    size: 114_182_909,
    sha256: "191cab6b6d0a8d12801a3f8d28ee4429d81200b627d17cd08f9976db65630e2c",
};

/// Those that sound natural enough: a mean of at least 4 of 5 from a model that predicts how people rate a voice
/// (docs/research/2026-12-23-read-aloud.md). A voice in another language also needs `language::unspoken` to let its texts through.
pub const VOICES: &[Voice] = &[
    Voice {
        id: "en-heart",
        name: "Heart",
        language: "en",
        speaks: "English (US)",
        reads: "en-us",
        style: Model {
            file: "voice-en-heart.bin",
            label: "voice Heart",
            url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/af_heart.bin",
            size: 522_240,
            sha256: "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b",
        },
    },
    Voice {
        id: "en-michael",
        name: "Michael",
        language: "en",
        speaks: "English (US)",
        reads: "en-us",
        style: Model {
            file: "voice-en-michael.bin",
            label: "voice Michael",
            url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/am_michael.bin",
            size: 522_240,
            sha256: "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1",
        },
    },
    Voice {
        id: "en-emma",
        name: "Emma",
        language: "en",
        speaks: "English (UK)",
        reads: "en-gb",
        style: Model {
            file: "voice-en-emma.bin",
            label: "voice Emma",
            url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/bf_emma.bin",
            size: 522_240,
            sha256: "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73",
        },
    },
];

/// The voice kept as `id`.
pub fn voice(id: &str) -> Option<&'static Voice> {
    VOICES.iter().find(|voice| voice.id == id)
}

/// Whether the model is one of a voice's files.
pub fn is_part_of_a_voice(model: &Model) -> bool {
    VOICES.iter().any(|voice| voice.models().contains(model))
}
