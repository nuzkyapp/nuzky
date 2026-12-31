#include <stdint.h>
#include <string.h>

static const uint8_t cs_eliska_codes[] = {
#embed "../../../assets/voices/cs-eliska.codes"
};
static const uint8_t cs_eliska_ogg[] = {
#embed "../../../assets/voices/cs-eliska.ogg"
};
static const uint8_t cs_jakub_codes[] = {
#embed "../../../assets/voices/cs-jakub.codes"
};
static const uint8_t cs_jakub_ogg[] = {
#embed "../../../assets/voices/cs-jakub.ogg"
};
static const uint8_t cs_klara_f32[] = {
#embed "../../../assets/voices/cs-klara.f32"
};
static const uint8_t cs_klara_ogg[] = {
#embed "../../../assets/voices/cs-klara.ogg"
};
static const uint8_t cs_marek_ogg[] = {
#embed "../../../assets/voices/cs-marek.ogg"
};
static const uint8_t cs_ondrej_codes[] = {
#embed "../../../assets/voices/cs-ondrej.codes"
};
static const uint8_t cs_ondrej_ogg[] = {
#embed "../../../assets/voices/cs-ondrej.ogg"
};
static const uint8_t cs_tereza_codes[] = {
#embed "../../../assets/voices/cs-tereza.codes"
};
static const uint8_t cs_tereza_ogg[] = {
#embed "../../../assets/voices/cs-tereza.ogg"
};
static const uint8_t en_emma_ogg[] = {
#embed "../../../assets/voices/en-emma.ogg"
};
static const uint8_t en_grace_codes[] = {
#embed "../../../assets/voices/en-grace.codes"
};
static const uint8_t en_grace_ogg[] = {
#embed "../../../assets/voices/en-grace.ogg"
};
static const uint8_t en_heart_ogg[] = {
#embed "../../../assets/voices/en-heart.ogg"
};
static const uint8_t en_michael_ogg[] = {
#embed "../../../assets/voices/en-michael.ogg"
};
static const uint8_t en_miles_codes[] = {
#embed "../../../assets/voices/en-miles.codes"
};
static const uint8_t en_miles_ogg[] = {
#embed "../../../assets/voices/en-miles.ogg"
};
static const uint8_t en_nora_codes[] = {
#embed "../../../assets/voices/en-nora.codes"
};
static const uint8_t en_nora_ogg[] = {
#embed "../../../assets/voices/en-nora.ogg"
};
static const uint8_t en_owen_codes[] = {
#embed "../../../assets/voices/en-owen.codes"
};
static const uint8_t en_owen_ogg[] = {
#embed "../../../assets/voices/en-owen.ogg"
};
static const uint8_t espeak_phontab[] = {
#embed "../vendor/share/espeak-ng-data/phontab"
};
static const uint8_t espeak_phonindex[] = {
#embed "../vendor/share/espeak-ng-data/phonindex"
};
static const uint8_t espeak_phondata[] = {
#embed "../vendor/share/espeak-ng-data/phondata"
};
static const uint8_t espeak_intonations[] = {
#embed "../vendor/share/espeak-ng-data/intonations"
};
static const uint8_t espeak_en_dict[] = {
#embed "../vendor/share/espeak-ng-data/en_dict"
};
static const uint8_t espeak_lang_en[] = {
#embed "../vendor/share/espeak-ng-data/lang/gmw/en"
};
static const uint8_t espeak_lang_en_us[] = {
#embed "../vendor/share/espeak-ng-data/lang/gmw/en-US"
};

static const uint8_t edgetam_memory_f32[] = {
#embed "edgetam-memory.f32"
};

static const struct {
  const char *name;
  const uint8_t *bytes;
  size_t length;
} files[] = {
  {"cs-eliska.codes", cs_eliska_codes, sizeof cs_eliska_codes},
  {"cs-eliska.ogg", cs_eliska_ogg, sizeof cs_eliska_ogg},
  {"cs-jakub.codes", cs_jakub_codes, sizeof cs_jakub_codes},
  {"cs-jakub.ogg", cs_jakub_ogg, sizeof cs_jakub_ogg},
  {"cs-klara.f32", cs_klara_f32, sizeof cs_klara_f32},
  {"cs-klara.ogg", cs_klara_ogg, sizeof cs_klara_ogg},
  {"cs-marek.ogg", cs_marek_ogg, sizeof cs_marek_ogg},
  {"cs-ondrej.codes", cs_ondrej_codes, sizeof cs_ondrej_codes},
  {"cs-ondrej.ogg", cs_ondrej_ogg, sizeof cs_ondrej_ogg},
  {"cs-tereza.codes", cs_tereza_codes, sizeof cs_tereza_codes},
  {"cs-tereza.ogg", cs_tereza_ogg, sizeof cs_tereza_ogg},
  {"edgetam-memory.f32", edgetam_memory_f32, sizeof edgetam_memory_f32},
  {"en-emma.ogg", en_emma_ogg, sizeof en_emma_ogg},
  {"en-grace.codes", en_grace_codes, sizeof en_grace_codes},
  {"en-grace.ogg", en_grace_ogg, sizeof en_grace_ogg},
  {"en-heart.ogg", en_heart_ogg, sizeof en_heart_ogg},
  {"en-michael.ogg", en_michael_ogg, sizeof en_michael_ogg},
  {"en-miles.codes", en_miles_codes, sizeof en_miles_codes},
  {"en-miles.ogg", en_miles_ogg, sizeof en_miles_ogg},
  {"en-nora.codes", en_nora_codes, sizeof en_nora_codes},
  {"en-nora.ogg", en_nora_ogg, sizeof en_nora_ogg},
  {"en-owen.codes", en_owen_codes, sizeof en_owen_codes},
  {"en-owen.ogg", en_owen_ogg, sizeof en_owen_ogg},
  {"espeak-ng/phontab", espeak_phontab, sizeof espeak_phontab},
  {"espeak-ng/phonindex", espeak_phonindex, sizeof espeak_phonindex},
  {"espeak-ng/phondata", espeak_phondata, sizeof espeak_phondata},
  {"espeak-ng/intonations", espeak_intonations, sizeof espeak_intonations},
  {"espeak-ng/en_dict", espeak_en_dict, sizeof espeak_en_dict},
  {"espeak-ng/lang/gmw/en", espeak_lang_en, sizeof espeak_lang_en},
  {"espeak-ng/lang/gmw/en-US", espeak_lang_en_us, sizeof espeak_lang_en_us},
};

/// The length of the file called `name`, one of assets/voices or of this folder, which is copied to `out` when it fits; -1 for another name.
int64_t nz_vision_file(const char *name, uint8_t *out, size_t room) {
  for (size_t i = 0; i < sizeof files / sizeof *files; i++) {
    if (strcmp(files[i].name, name)) continue;
    if (files[i].length <= room) memcpy(out, files[i].bytes, files[i].length);
    return (int64_t)files[i].length;
  }
  return -1;
}
