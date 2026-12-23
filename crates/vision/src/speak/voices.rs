use crate::models::Model;

/// How a voice is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Engine {
    Piper { model: Model },
    Kokoro { style: Model },
}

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
    /// What it says to be heard before there is a text.
    pub sample: &'static str,
    pub engine: Engine,
}

impl Voice {
    /// The files it needs.
    pub fn models(&self) -> Vec<Model> {
        match self.engine {
            Engine::Piper { model } => vec![model],
            Engine::Kokoro { style } => vec![KOKORO, style],
        }
    }
}

/// The languages of the voices, as eSpeak NG names their dictionaries (crates/vision/Cargo.toml).
pub const ESPEAK_LANGUAGES: &[&str] = &["cs", "de", "en", "es", "fr", "it", "nl", "pl", "pt", "ro"];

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

/// By language, those whose words Whisper recognised best and that sound most natural (docs/research/2026-12-23-read-aloud.md).
pub const VOICES: &[Voice] = &[
    Voice {
        id: "en-heart",
        name: "Heart",
        language: "en",
        speaks: "English (US)",
        reads: "en-us",
        sample: "Hi there. This is how I would sound in your video.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-en-heart.bin",
                label: "voice Heart",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/af_heart.bin",
                size: 522_240,
                sha256: "d583ccff3cdca2f7fae535cb998ac07e9fcb90f09737b9a41fa2734ec44a8f0b",
            },
        },
    },
    Voice {
        id: "en-michael",
        name: "Michael",
        language: "en",
        speaks: "English (US)",
        reads: "en-us",
        sample: "Hi there. This is how I would sound in your video.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-en-michael.bin",
                label: "voice Michael",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/am_michael.bin",
                size: 522_240,
                sha256: "1d1f21dd8da39c30705cd4c75d039d265e9bc4a2a93ed09bc9e1b1225eb95ba1",
            },
        },
    },
    Voice {
        id: "en-emma",
        name: "Emma",
        language: "en",
        speaks: "English (UK)",
        reads: "en-gb",
        sample: "Hi there. This is how I would sound in your video.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-en-emma.bin",
                label: "voice Emma",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/bf_emma.bin",
                size: 522_240,
                sha256: "669fe0647f9dd04fcab92f1439a40eeb4c8b4ab1f82e4996fe3d918ce4a63b73",
            },
        },
    },
    Voice {
        id: "en-george",
        name: "George",
        language: "en",
        speaks: "English (UK)",
        reads: "en-gb",
        sample: "Hi there. This is how I would sound in your video.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-en-george.bin",
                label: "voice George",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/bm_george.bin",
                size: 522_240,
                sha256: "c4b235a4c1f2cd3b939fed08b899ce9385638b763f7b73a59616c4fc9bd6c9bc",
            },
        },
    },
    Voice {
        id: "cs-jirka",
        name: "Jirka",
        language: "cs",
        speaks: "Czech",
        reads: "cs",
        sample: "Dobrý den. Takhle bych zněl ve vašem videu.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-cs-jirka.onnx",
                label: "voice Jirka",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/cs/cs_CZ/jirka/medium/cs_CZ-jirka-medium.onnx",
                size: 63_221_984,
                sha256: "9bc0b76bb8f26e1d542bf7ed2ce8a6c764605a5f6edcc7663bd637d0b684c5d9",
            },
        },
    },
    Voice {
        id: "nl-pim",
        name: "Pim",
        language: "nl",
        speaks: "Dutch",
        reads: "nl",
        sample: "Hallo. Zo zou ik klinken in je video.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-nl-pim.onnx",
                label: "voice Pim",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/nl/nl_NL/pim/medium/nl_NL-pim-medium.onnx",
                size: 63_221_984,
                sha256: "1e1ed370c3b60ca734e525bdcd1f05f71b42bfb0a15693f1e89c012d72052d2a",
            },
        },
    },
    Voice {
        id: "nl-alex",
        name: "Alex",
        language: "nl",
        speaks: "Dutch",
        reads: "nl",
        sample: "Hallo. Zo zou ik klinken in je video.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-nl-alex.onnx",
                label: "voice Alex",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/nl/nl_NL/alex/medium/nl_NL-alex-medium.onnx",
                size: 63_221_984,
                sha256: "758fa64ec461545972fc3e509511b48849c6f3f5c821ad55c71d9741d4352bdc",
            },
        },
    },
    Voice {
        id: "fr-siwis",
        name: "Siwis",
        language: "fr",
        speaks: "French",
        reads: "fr-fr",
        sample: "Bonjour. Voici comment je parlerais dans votre vidéo.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-fr-siwis.bin",
                label: "voice Siwis",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/ff_siwis.bin",
                size: 522_240,
                sha256: "a35f5675ad08948e326ae75fd0ea16ba5d0042e4f76b5f3d1df77d0a48c54861",
            },
        },
    },
    Voice {
        id: "de-kerstin",
        name: "Kerstin",
        language: "de",
        speaks: "German",
        reads: "de",
        sample: "Hallo. So würde ich in deinem Video klingen.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-de-kerstin.onnx",
                label: "voice Kerstin",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/de/de_DE/kerstin/medium/de_DE-kerstin-medium.onnx",
                size: 63_221_984,
                sha256: "c56d70475fb99248a20e60dafbcd107475e60d7e01deec18ba65201d288d015d",
            },
        },
    },
    Voice {
        id: "de-thorsten",
        name: "Thorsten",
        language: "de",
        speaks: "German",
        reads: "de",
        sample: "Hallo. So würde ich in deinem Video klingen.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-de-thorsten.onnx",
                label: "voice Thorsten",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/de/de_DE/thorsten/medium/de_DE-thorsten-medium.onnx",
                size: 63_221_984,
                sha256: "fd270eb3d1ebf91d763f8a0f949b1b1bebdfefaea18c3aaf8577dd34536e064f",
            },
        },
    },
    Voice {
        id: "it-sara",
        name: "Sara",
        language: "it",
        speaks: "Italian",
        reads: "it",
        sample: "Ciao. Ecco come parlerei nel tuo video.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-it-sara.bin",
                label: "voice Sara",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/if_sara.bin",
                size: 522_240,
                sha256: "409b69248798fcdc2542330c76953d230710f19b057e59cb82fdc3c4cf71265c",
            },
        },
    },
    Voice {
        id: "it-nicola",
        name: "Nicola",
        language: "it",
        speaks: "Italian",
        reads: "it",
        sample: "Ciao. Ecco come parlerei nel tuo video.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-it-nicola.bin",
                label: "voice Nicola",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/im_nicola.bin",
                size: 522_240,
                sha256: "bc578e510d52a96d6940d46f12e96d7b3df00905dbea075113226d100e6e1ab0",
            },
        },
    },
    Voice {
        id: "pl-gosia",
        name: "Gosia",
        language: "pl",
        speaks: "Polish",
        reads: "pl",
        sample: "Cześć. Tak brzmiałby mój głos w twoim filmie.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-pl-gosia.onnx",
                label: "voice Gosia",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/pl/pl_PL/gosia/medium/pl_PL-gosia-medium.onnx",
                size: 63_221_984,
                sha256: "d322ded1f1daffeab41bbacd43d6f62ac83a4a5d4d63a297aa39f345f506b358",
            },
        },
    },
    Voice {
        id: "pl-darkman",
        name: "Darkman",
        language: "pl",
        speaks: "Polish",
        reads: "pl",
        sample: "Cześć. Tak brzmiałby mój głos w twoim filmie.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-pl-darkman.onnx",
                label: "voice Darkman",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/pl/pl_PL/darkman/medium/pl_PL-darkman-medium.onnx",
                size: 63_221_984,
                sha256: "cf757ee307e3a7c23d5d8f69934deab51683d01c1c6be376d3e13146020f1530",
            },
        },
    },
    Voice {
        id: "pt-dora",
        name: "Dora",
        language: "pt",
        speaks: "Portuguese (Brazil)",
        reads: "pt-br",
        sample: "Olá. É assim que eu falaria no seu vídeo.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-pt-dora.bin",
                label: "voice Dora",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/pf_dora.bin",
                size: 522_240,
                sha256: "3da7b5b2d91847ebf5646f57631af6ececae3c29a89cd300f06edf9aa6cfe9ee",
            },
        },
    },
    Voice {
        id: "pt-alex",
        name: "Alex",
        language: "pt",
        speaks: "Portuguese (Brazil)",
        reads: "pt-br",
        sample: "Olá. É assim que eu falaria no seu vídeo.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-pt-alex.bin",
                label: "voice Alex",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/pm_alex.bin",
                size: 522_240,
                sha256: "0175c753f59c54e7fd5a995bedef0c5ff2fb67e0043dd3dcb2ae74ec2acbeb2a",
            },
        },
    },
    Voice {
        id: "ro-mihai",
        name: "Mihai",
        language: "ro",
        speaks: "Romanian",
        reads: "ro",
        sample: "Bună. Așa aș suna în videoclipul tău.",
        engine: Engine::Piper {
            model: Model {
                file: "voice-ro-mihai.onnx",
                label: "voice Mihai",
                url: "https://huggingface.co/rhasspy/piper-voices/resolve/97f2183611472245675bc257b5849a85ad0e853e/ro/ro_RO/mihai/medium/ro_RO-mihai-medium.onnx",
                size: 63_221_984,
                sha256: "ac9e1be65c059279c53500f11e8c276657c7e48a2d33b733add35dbe75748e29",
            },
        },
    },
    Voice {
        id: "es-dora",
        name: "Dora",
        language: "es",
        speaks: "Spanish",
        reads: "es",
        sample: "Hola. Así sonaría mi voz en tu vídeo.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-es-dora.bin",
                label: "voice Dora",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/ef_dora.bin",
                size: 522_240,
                sha256: "f66ec66bd295acb18372e37008533a9a3228483ccd294e7538d5d9294ac9a532",
            },
        },
    },
    Voice {
        id: "es-alex",
        name: "Alex",
        language: "es",
        speaks: "Spanish",
        reads: "es",
        sample: "Hola. Así sonaría mi voz en tu vídeo.",
        engine: Engine::Kokoro {
            style: Model {
                file: "voice-es-alex.bin",
                label: "voice Alex",
                url: "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX-timestamped/resolve/dd4401a9add81ac692d20e240d22ec9dda82cc29/voices/em_alex.bin",
                size: 522_240,
                sha256: "27809e9eafdcbcfff90a3016c697568676531de2a2c39cee29c96c7bd6b83e95",
            },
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
