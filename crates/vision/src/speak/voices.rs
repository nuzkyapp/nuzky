use std::borrow::Cow;
use std::path::PathBuf;

use nuzky_engine::model::OWN_VOICE;

use crate::models::Model;

/// A voice text can be read aloud with.
#[derive(Clone, Debug, PartialEq)]
pub struct Voice {
    /// Kept in projects with the text it read.
    pub id: Cow<'static, str>,
    pub name: Cow<'static, str>,
    /// ISO code of the language it speaks.
    pub language: Cow<'static, str>,
    /// The language and accent as people read them.
    pub speaks: Cow<'static, str>,
    /// "Woman" or "Man", as it sounds.
    pub sounds: &'static str,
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
        /// What makes the voice, 192 numbers of 32 bits.
        voice: &'static [u8; 768],
    },
    Supertonic {
        style: Model,
    },
    /// MOSS-TTS Local, the natural voices.
    Moss {
        /// What messages call its download, as all of these share one model.
        label: &'static str,
        /// What makes the voice: the codes of a few seconds of it, frame after frame.
        codes: &'static str,
    },
    /// Ming 3.0, a person's own voice.
    Ming(Person),
    /// ElevenLabs, on the user's account there: nothing of it is on this computer.
    ElevenLabs {
        /// Its id at ElevenLabs.
        voice: String,
        /// The user cloned or designed it.
        mine: bool,
        /// The code of the language it speaks best, when that is known.
        native: Option<String>,
    },
}

/// What Nuzky keeps of a person's voice, made from a recording that is gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// The 192 numbers the model knows the voice by.
    pub numbers: Vec<f32>,
    /// The file with the model itself saying a sentence in the voice, mono samples of 32 bits at 44.1 kHz. What it
    /// reads goes on from there.
    pub clip: PathBuf,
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

/// How the id of a voice of the user's ElevenLabs account starts.
pub const ELEVENLABS_VOICE: &str = "elevenlabs-";

/// What a person's own voice takes while it reads, in megabytes.
pub const OWN_MEMORY_MB: u32 = 2_200;

impl Voice {
    /// A voice made from a person's own recording; `id` starts with `OWN_VOICE`.
    pub fn own(id: String, name: String, person: Person) -> Self {
        Self {
            id: Cow::Owned(id),
            name: Cow::Owned(name),
            language: Cow::Borrowed("en"),
            speaks: Cow::Borrowed("English"),
            sounds: "Your own",
            engine: Engine::Ming(person),
            optional: true,
            caution: Some(
                "This is a computer voice made from your recording, not you speaking. Check its words before you publish.",
            ),
            terms: None,
            sample: &[],
        }
    }

    /// The voice `id` of the user's ElevenLabs account, whose `engine` is `Engine::ElevenLabs`, speaking `language`.
    pub fn elevenlabs(
        id: &str,
        engine: Engine,
        name: String,
        sounds: &'static str,
        (language, speaks): (String, String),
    ) -> Self {
        Self {
            id: Cow::Owned(format!("{ELEVENLABS_VOICE}{id}-{language}")),
            name: Cow::Owned(name),
            language: Cow::Owned(language),
            speaks: Cow::Owned(speaks),
            sounds,
            engine,
            optional: false,
            caution: None,
            terms: None,
            sample: &[],
        }
    }

    pub fn is_own(&self) -> bool {
        self.id.starts_with(OWN_VOICE)
    }

    /// Whether it sounds like a person speaking, from a model too large for some computers.
    pub fn natural(&self) -> bool {
        matches!(self.engine, Engine::Moss { .. })
    }

    /// Whether nuzky-speaker says it, which is listened to for its words.
    pub fn apart(&self) -> bool {
        matches!(self.engine, Engine::Moss { .. } | Engine::Ming(_))
    }

    /// The memory it takes while it reads a minute of speech, in megabytes, as measured on a Mac.
    pub fn memory_mb(&self) -> u32 {
        match self.engine {
            Engine::Kokoro { .. } => 600,
            Engine::Supertonic { .. } => 900,
            Engine::Zonos { .. } => 1_200,
            Engine::Moss { .. } => 7_000,
            Engine::Ming(_) => OWN_MEMORY_MB,
            Engine::ElevenLabs { .. } => 0,
        }
    }

    /// The files it needs.
    pub fn models(&self) -> Vec<Model> {
        match &self.engine {
            Engine::Kokoro { style, .. } => vec![KOKORO, *style],
            Engine::Zonos { .. } => vec![ZONOS, ZONOS_SOUND],
            Engine::Supertonic { style } => [SUPERTONIC.as_slice(), &[*style]].concat(),
            Engine::Moss { label, .. } => vec![Model { label, ..MOSS }],
            Engine::Ming(_) => vec![MING],
            Engine::ElevenLabs { .. } => Vec::new(),
        }
    }

    /// What it says to be heard before it is downloaded.
    pub fn sample_text(&self) -> &'static str {
        match &*self.language {
            "cs" => {
                "Stříhat tohle video trvalo tři týdny. A upřímně? Málem skončilo v koši. Pak stačilo změnit jednu věc."
            }
            "de" => {
                "Dieses Video zu schneiden hat drei Wochen gedauert. Und ehrlich? Es wäre fast im Müll gelandet. Dann habe ich eine Sache geändert."
            }
            "es" => {
                "Editar este vídeo me llevó tres semanas. ¿Y sinceramente? Casi acaba en la basura. Luego cambié una sola cosa."
            }
            "fr" => {
                "Monter cette vidéo m'a pris trois semaines. Et franchement ? Elle a failli finir à la poubelle. Puis j'ai changé une seule chose."
            }
            "it" => {
                "Montare questo video ha richiesto tre settimane. E sinceramente? Stava per finire nel cestino. Poi ho cambiato una cosa sola."
            }
            "nl" => {
                "Het monteren van deze video duurde drie weken. En eerlijk? Hij was bijna in de prullenbak beland. Toen veranderde ik één ding."
            }
            "pl" => {
                "Montaż tego filmu zajął trzy tygodnie. A szczerze? Prawie wylądował w koszu. Potem wystarczyło zmienić jedną rzecz."
            }
            "pt" => {
                "Editar este vídeo levou três semanas. E sinceramente? Ele quase foi parar no lixo. Depois mudei só uma coisa."
            }
            "ro" => {
                "Editarea acestui videoclip a durat trei săptămâni. Și sincer? Era cât pe ce să ajungă la gunoi. Apoi am schimbat un singur lucru."
            }
            "ru" => {
                "Монтаж этого видео занял три недели. И честно? Оно чуть не оказалось в корзине. Потом хватило изменить одну вещь."
            }
            "tr" => {
                "Bu videoyu düzenlemek üç hafta sürdü. Dürüst olmak gerekirse? Neredeyse çöpe gidiyordu. Sonra tek bir şeyi değiştirdim."
            }
            _ => {
                "Editing this video took three weeks. And honestly? It almost ended up in the trash. Then I changed one thing."
            }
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

/// MOSS-TTS Local 1.5 with 4.5 billion parameters and its decoder by OpenMOSS, Apache-2.0, in 8 bits as audio.cpp packs
/// them, run by nuzky-speaker (`natural`).
pub const MOSS: Model = Model {
    file: "moss-tts-local-v1.5-q8_0.gguf",
    label: "natural voices",
    url: "https://huggingface.co/audio-cpp/audio.cpp-gguf/resolve/11e3c47bb075d56ca5ecce2a71efd10a912188a9/MOSS-TTS-Local-v1.5-GGUF/moss-tts-local-v1.5-q8_0.gguf",
    size: 7_512_224_256,
    sha256: "d465210814e60cc09224b33bf272bde519c871dda76997a8c17aed4878d1ba9a",
};

/// Ming 3.0 TTS with 0.5 billion parameters by inclusionAI, MIT, in 8 bits as audio.cpp packs it, run by nuzky-speaker.
pub const MING: Model = Model {
    file: "ming-3.0-tts-0.5b-q8_0.gguf",
    label: "model for your own voice",
    url: "https://huggingface.co/audio-cpp/Ming-3.0-TTS-0.5B-GGUF/resolve/2eb8d37c7f10672e69c8aa33091baa04c461b66c/ming-3.0-tts-0.5b-q8_0.gguf",
    size: 1_742_280_896,
    sha256: "fcf2aa25e8e9cf2065a936e506581735c64d6255fb7869f09fbb61a2dde09aa1",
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

/// What the voices of a language say that nobody who speaks it has listened to (docs/research/2027-01-01-more-voices.md).
#[cfg(not(any(target_os = "ios", target_os = "android")))]
const UNTRIED: &str =
    "Experimental: nobody has properly tried this voice yet. Listen to the speech before you publish.";

/// A natural voice, its codes and sample in files called as its id. Phones have neither the memory nor the program for
/// them.
#[cfg(not(any(target_os = "ios", target_os = "android")))]
macro_rules! natural {
    ($id:literal, $name:literal, $language:literal, $speaks:literal, $sounds:literal) => {
        natural!($id, $name, $language, $speaks, $sounds, None)
    };
    ($id:literal, $name:literal, $language:literal, $speaks:literal, $sounds:literal, $caution:expr) => {
        Voice {
            id: Cow::Borrowed($id),
            name: Cow::Borrowed($name),
            language: Cow::Borrowed($language),
            speaks: Cow::Borrowed($speaks),
            sounds: $sounds,
            engine: Engine::Moss {
                label: concat!("voice ", $name),
                codes: include_str!(concat!("../../../../assets/voices/", $id, ".codes")),
            },
            optional: true,
            caution: $caution,
            terms: None,
            sample: include_bytes!(concat!("../../../../assets/voices/", $id, ".ogg")),
        }
    };
}

/// The natural voices, then the light ones, which sound more like a computer (docs/research/2026-12-23-natural-voices.md).
/// A voice in another language also needs `language::unspoken` to let its texts through.
pub const VOICES: &[Voice] = &[
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("en-owen", "Owen", "en", "English", "Man"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("en-grace", "Grace", "en", "English", "Woman"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("en-miles", "Miles", "en", "English", "Man"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("en-nora", "Nora", "en", "English", "Woman"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("cs-jakub", "Jakub", "cs", "Czech", "Man"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("cs-eliska", "Eliška", "cs", "Czech", "Woman"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("cs-ondrej", "Ondřej", "cs", "Czech", "Man"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("cs-tereza", "Tereza", "cs", "Czech", "Woman"),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("de-jonas", "Jonas", "de", "German", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("de-lena", "Lena", "de", "German", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("fr-hugo", "Hugo", "fr", "French", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("fr-camille", "Camille", "fr", "French", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("es-mateo", "Mateo", "es", "Spanish", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("es-lucia", "Lucía", "es", "Spanish", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("it-marco", "Marco", "it", "Italian", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("it-giulia", "Giulia", "it", "Italian", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("nl-daan", "Daan", "nl", "Dutch", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("nl-sanne", "Sanne", "nl", "Dutch", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("pl-jan", "Jan", "pl", "Polish", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("pl-zofia", "Zofia", "pl", "Polish", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("pt-rafael", "Rafael", "pt", "Portuguese", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("pt-beatriz", "Beatriz", "pt", "Portuguese", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("ro-andrei", "Andrei", "ro", "Romanian", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("ro-ioana", "Ioana", "ro", "Romanian", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("ru-ivan", "Ivan", "ru", "Russian", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("ru-olga", "Olga", "ru", "Russian", "Woman", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("tr-emre", "Emre", "tr", "Turkish", "Man", Some(UNTRIED)),
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    natural!("tr-elif", "Elif", "tr", "Turkish", "Woman", Some(UNTRIED)),
    Voice {
        id: Cow::Borrowed("en-heart"),
        name: Cow::Borrowed("Heart"),
        language: Cow::Borrowed("en"),
        speaks: Cow::Borrowed("English (US)"),
        sounds: "Woman",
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
        language: Cow::Borrowed("en"),
        speaks: Cow::Borrowed("English (US)"),
        sounds: "Man",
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
        language: Cow::Borrowed("en"),
        speaks: Cow::Borrowed("English (UK)"),
        sounds: "Woman",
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
    Voice {
        id: Cow::Borrowed("cs-klara"),
        name: Cow::Borrowed("Klára"),
        language: Cow::Borrowed("cs"),
        speaks: Cow::Borrowed("Czech"),
        sounds: "Woman",
        engine: Engine::Zonos { voice: include_bytes!("../../../../assets/voices/cs-klara.f32") },
        optional: true,
        caution: Some(
            "Klára's Czech is not perfect: she stresses or says a word oddly now and then. Check the speech before you publish.",
        ),
        terms: None,
        sample: include_bytes!("../../../../assets/voices/cs-klara.ogg"),
    },
    Voice {
        id: Cow::Borrowed("cs-marek"),
        name: Cow::Borrowed("Marek"),
        language: Cow::Borrowed("cs"),
        speaks: Cow::Borrowed("Czech"),
        sounds: "Man",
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

/// The voice these are the files of, with what else it may need after its own.
pub fn voice_of(models: &[Model]) -> Option<&'static Voice> {
    VOICES.iter().find(|voice| models.starts_with(&voice.models()))
}
