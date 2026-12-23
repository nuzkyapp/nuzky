use std::borrow::Cow;

use nuzky_engine::model::OWN_VOICE;

use super::language::czech_or_english;
use crate::models::Model;

/// A voice text can be read aloud with.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    /// Kept in projects with the text it read.
    pub id: Cow<'static, str>,
    pub name: Cow<'static, str>,
    /// ISO code of the language it speaks; of a person's own voice, the one they recorded it in.
    pub language: &'static str,
    /// The language and accent as people read them.
    pub speaks: &'static str,
    /// How it speaks.
    pub engine: Engine,
    /// It is downloaded only once the person chose it and said yes, not along the way as they first use it.
    pub optional: bool,
    /// What to expect of a voice that is not as good as the others.
    pub caution: Option<&'static str>,
    /// What the person must agree to before it is downloaded.
    pub terms: Option<&'static Terms>,
    /// It saying `sample_text`, to be heard before it is downloaded (scripts/build-voices.py); empty for a person's own.
    pub sample: &'static [u8],
}

/// What ZONOS3 Mini knows a voice by: 192 numbers of 32 bits.
pub type Numbers = [u8; 768];

/// What a voice speaks with.
#[derive(Clone, Debug, PartialEq)]
pub enum Engine {
    Kokoro {
        /// eSpeak NG's name of the language.
        reads: &'static str,
        /// Its style vectors, one for each length of what it says.
        style: Model,
    },
    Zonos {
        /// What makes the voice, `Numbers`.
        voice: Cow<'static, [u8]>,
    },
    Supertonic {
        style: Model,
    },
}

/// The conditions a model's authors set for everyone who uses it.
#[derive(Debug, PartialEq)]
pub struct Terms {
    pub name: &'static str,
    /// The whole licence, at the files the voice is downloaded from.
    pub url: &'static str,
    /// What the person has to do.
    pub duty: &'static str,
    /// What the voice must not be used for.
    pub forbidden: &'static [&'static str],
}

impl Voice {
    /// A voice made from a person's own recording in `language`; `id` starts with `OWN_VOICE`. One recorded in Czech reads
    /// English as well as the others do, but one recorded in English gets every fifth Czech word wrong
    /// (docs/research/2026-12-23-own-voice.md), so it reads English alone.
    pub fn own(id: String, name: String, language: &'static str, numbers: Numbers) -> Self {
        Self {
            id: Cow::Owned(id),
            name: Cow::Owned(name),
            language,
            speaks: if language == "cs" { "Czech and English" } else { "English" },
            engine: Engine::Zonos { voice: Cow::Owned(numbers.to_vec()) },
            optional: true,
            caution: Some(
                "This is a computer voice made from your recording, not you speaking. Check its words before you publish.",
            ),
            terms: None,
            sample: &[],
        }
    }

    pub fn is_own(&self) -> bool {
        self.id.starts_with(OWN_VOICE)
    }

    /// The language it reads `text` in; a person's own voice that was recorded in Czech reads both.
    pub fn reads(&self, text: &str) -> &'static str {
        if self.is_own() && self.language == "cs" { czech_or_english(text) } else { self.language }
    }

    /// The files it needs.
    pub fn models(&self) -> Vec<Model> {
        match &self.engine {
            Engine::Kokoro { style, .. } => vec![KOKORO, *style],
            Engine::Zonos { .. } => vec![ZONOS, ZONOS_SOUND],
            Engine::Supertonic { style } => [SUPERTONIC.as_slice(), &[*style]].concat(),
        }
    }

    /// What it says to be heard before it is downloaded.
    pub fn sample_text(&self) -> &'static str {
        match self.language {
            "cs" => "Ahoj. Takhle budu znít ve vašem videu.",
            _ => "Hi there. This is how I would sound in your video.",
        }
    }
}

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

/// ZONOS3 Mini by Zyphra, Apache-2.0, its weights in 4 and 8 bits as the authors publish them.
pub const ZONOS: Model = Model {
    file: "zonos3-mini-backbone-ptq.gguf",
    label: "voice model, speaking part",
    url: "https://huggingface.co/Zyphra/ZONOS3-Mini/resolve/8843977b1f3340c2bd8d7082692809ad5189e33c/gguf/backbone-ptq.gguf",
    size: 663_150_624,
    sha256: "66fceb6d73a8c30bde80249e4112bb308380ab7f3384fa11c8e4048115e4ceec",
};

pub const ZONOS_SOUND: Model = Model {
    file: "zonos3-mini-zac-keep2.gguf",
    label: "voice model, sound part",
    url: "https://huggingface.co/Zyphra/ZONOS3-Mini/resolve/8843977b1f3340c2bd8d7082692809ad5189e33c/gguf/zac-keep2.gguf",
    size: 452_325_440,
    sha256: "834e5b70b88294afc3c702a478487e0664dcc6b574c16fc6167d72444aabeafd",
};

/// The part of ZONOS3 Mini that hears whose voice a recording is, to make a person's own voice.
pub const ZONOS_PERSON: Model = Model {
    file: "zonos3-mini-spk-encoder.gguf",
    label: "voice model, listening part",
    url: "https://huggingface.co/Zyphra/ZONOS3-Mini/resolve/8843977b1f3340c2bd8d7082692809ad5189e33c/gguf/spk-encoder.gguf",
    size: 45_385_728,
    sha256: "9539f340b70be246005403b9c254732e180e85e0b3c57fb1973f0d6bc6c59bdc",
};

/// Supertonic 3 by Supertone, OpenRAIL-M (`SUPERTONIC_TERMS`): how long a text takes, the text, the codes, the sound and
/// the letters it knows.
pub const SUPERTONIC: [Model; 5] = [
    Model {
        file: "supertonic-3-duration.onnx",
        label: "voice model, length part",
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/duration_predictor.onnx",
        size: 3_700_147,
        sha256: "c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db",
    },
    Model {
        file: "supertonic-3-text.onnx",
        label: "voice model, text part",
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/text_encoder.onnx",
        size: 36_416_150,
        sha256: "c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff",
    },
    Model {
        file: "supertonic-3-codes.onnx",
        label: "voice model, speaking part",
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/vector_estimator.onnx",
        size: 256_534_781,
        sha256: "883ac868ea0275ef0e991524dc64f16b3c0376efd7c320af6b53f5b780d7c61c",
    },
    Model {
        file: "supertonic-3-sound.onnx",
        label: "voice model, sound part",
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/vocoder.onnx",
        size: 101_424_195,
        sha256: "085de76dd8e8d5836d6ca66826601f615939218f90e519f70ee8a36ed2a4c4ba",
    },
    Model {
        file: "supertonic-3-letters.json",
        label: "voice model, letters",
        url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/onnx/unicode_indexer.json",
        size: 277_676,
        sha256: "9bf7346e43883a81f8645c81224f786d43c5b57f3641f6e7671a7d6c493cb24f",
    },
];

/// Attachment A of its licence and section 6, in plain words; the licence itself is what counts.
pub const SUPERTONIC_TERMS: Terms = Terms {
    name: "BigScience Open RAIL-M",
    url: "https://huggingface.co/Supertone/supertonic-3/blob/3cadd1ee6394adea1bd021217a0e650ede09a323/LICENSE",
    duty: "Wherever you publish the speech, say clearly that a computer made the voice.",
    forbidden: &[
        "breaking the law",
        "exploiting or harming minors",
        "false information meant to harm others",
        "personal data that can be used to harm someone",
        "defaming, disparaging or harassing others",
        "posing as someone without their consent",
        "automated decisions that affect someone's legal rights",
        "discriminating against people or groups, or harming them for how they behave or who they are",
        "exploiting the weaknesses of a group to change how its people behave in a way that harms someone",
        "medical advice or reading medical results",
        "justice, law enforcement, immigration or asylum, such as predicting that someone will commit a crime",
    ],
};

/// Those that sound natural enough: a mean of at least 4 of 5 from a model that predicts how people rate a voice
/// (docs/research/2026-12-23-read-aloud.md). A voice in another language also needs `language::unspoken` to let its texts through.
pub const VOICES: &[Voice] = &[
    Voice {
        id: Cow::Borrowed("en-heart"),
        name: Cow::Borrowed("Heart"),
        language: "en",
        speaks: "English (US)",
        engine: Engine::Kokoro {
            reads: "en-us",
            style: Model {
                file: "voice-en-heart.bin",
                label: "voice Heart",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/af_heart.bin",
                size: 522_240,
                sha256: "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b",
            },
        },
        optional: false,
        caution: None,
        terms: None,
        sample: include_bytes!("../../../../assets/voices/en-heart.ogg"),
    },
    Voice {
        id: Cow::Borrowed("en-michael"),
        name: Cow::Borrowed("Michael"),
        language: "en",
        speaks: "English (US)",
        engine: Engine::Kokoro {
            reads: "en-us",
            style: Model {
                file: "voice-en-michael.bin",
                label: "voice Michael",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/am_michael.bin",
                size: 522_240,
                sha256: "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1",
            },
        },
        optional: false,
        caution: None,
        terms: None,
        sample: include_bytes!("../../../../assets/voices/en-michael.ogg"),
    },
    Voice {
        id: Cow::Borrowed("en-emma"),
        name: Cow::Borrowed("Emma"),
        language: "en",
        speaks: "English (UK)",
        engine: Engine::Kokoro {
            reads: "en-gb",
            style: Model {
                file: "voice-en-emma.bin",
                label: "voice Emma",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/bf_emma.bin",
                size: 522_240,
                sha256: "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73",
            },
        },
        optional: false,
        caution: None,
        terms: None,
        sample: include_bytes!("../../../../assets/voices/en-emma.ogg"),
    },
    // Phones have neither the memory nor the room for the Czech voices.
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    Voice {
        id: Cow::Borrowed("cs-klara"),
        name: Cow::Borrowed("Klára"),
        language: "cs",
        speaks: "Czech",
        engine: Engine::Zonos {
            voice: Cow::Borrowed(include_bytes!("../../../../assets/voices/cs-klara.f32").as_slice()),
        },
        optional: true,
        caution: Some(
            "Klára's Czech is not perfect: she stresses or says a word oddly now and then. Check the speech before you publish.",
        ),
        terms: None,
        sample: include_bytes!("../../../../assets/voices/cs-klara.ogg"),
    },
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    Voice {
        id: Cow::Borrowed("cs-marek"),
        name: Cow::Borrowed("Marek"),
        language: "cs",
        speaks: "Czech",
        engine: Engine::Supertonic {
            style: Model {
                file: "voice-cs-marek.json",
                label: "voice Marek",
                url: "https://huggingface.co/Supertone/supertonic-3/resolve/3cadd1ee6394adea1bd021217a0e650ede09a323/voice_styles/M4.json",
                size: 291_522,
                sha256: "ca8eefad4fcd989c9379032ff3e50738adc547eeb5e221b82593a6d7b3bac303",
            },
        },
        optional: true,
        caution: Some(
            "Marek's Czech is not perfect: he stresses or says a word oddly now and then. Check the speech before you publish.",
        ),
        terms: Some(&SUPERTONIC_TERMS),
        sample: include_bytes!("../../../../assets/voices/cs-marek.ogg"),
    },
];

/// The voice kept as `id`.
pub fn voice(id: &str) -> Option<&'static Voice> {
    VOICES.iter().find(|voice| voice.id == id)
}

/// The voice these are the files of.
pub fn voice_of(models: &[Model]) -> Option<&'static Voice> {
    VOICES.iter().find(|voice| voice.models() == models)
}
