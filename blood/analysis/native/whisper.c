#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "whisper.h"

void whisper_decode_region_with_state(struct whisper_state *state, int from, int len, bool encoded, const bool *heard,
                                      int n_heard);

/// A loaded model with the state it recognises in, and what the thread that waits for it says and asks.
typedef struct {
  struct whisper_context *context;
  struct whisper_state *state;
  _Atomic int32_t stop;
  _Atomic int32_t percent;
  _Atomic int32_t polls;
} Recogniser;

typedef struct {
  int32_t threads;
  int32_t max_tokens;
  int32_t language;
  int32_t detect;
} Asked;

typedef struct {
  int32_t id;
  float p;
  float plog;
  int32_t reserved;
  int64_t t0;
  int64_t t1;
} Token;

static bool stopped(void *data) {
  Recogniser *r = data;
  atomic_fetch_add(&r->polls, 1);
  return atomic_load(&r->stop) != 0;
}

static void reached(struct whisper_context *context, struct whisper_state *state, int percent, void *data) {
  (void)context;
  (void)state;
  atomic_store(&((Recogniser *)data)->percent, percent);
}

Recogniser *nz_whisper_open(const char *model, bool gpu, bool flash) {
  Recogniser *r = calloc(1, sizeof *r);
  if (!r) return NULL;
  struct whisper_context_params params = whisper_context_default_params();
  params.use_gpu = gpu;
  params.flash_attn = flash;
  r->context = whisper_init_from_file_with_params_no_state(model, params);
  if (r->context) return r;
  free(r);
  return NULL;
}

void nz_whisper_close(Recogniser *r) {
  if (r->state) whisper_free_state(r->state);
  whisper_free(r->context);
  free(r);
}

bool nz_whisper_new_state(Recogniser *r) {
  if (r->state) whisper_free_state(r->state);
  r->state = whisper_init_state(r->context);
  return r->state != NULL;
}

void nz_whisper_stop(Recogniser *r, bool on) { atomic_store(&r->stop, on); }
int32_t nz_whisper_percent(Recogniser *r) { return atomic_load(&r->percent); }
int32_t nz_whisper_polls(Recogniser *r) { return atomic_load(&r->polls); }
int32_t nz_whisper_audio_layers(Recogniser *r) { return whisper_model_n_audio_layer(r->context); }
int32_t nz_whisper_text_layers(Recogniser *r) { return whisper_model_n_text_layer(r->context); }
int32_t nz_whisper_end_token(Recogniser *r) { return whisper_token_eot(r->context); }

int32_t nz_whisper_tokenize(Recogniser *r, const char *text, int32_t *out, size_t room) {
  return whisper_tokenize(r->context, text, out, (int)room);
}

void nz_whisper_region(Recogniser *r, int32_t from, int32_t len, bool encoded, const uint8_t *heard, size_t frames) {
  whisper_decode_region_with_state(r->state, from, len, encoded, (const bool *)heard, (int)frames);
}

int32_t nz_whisper_full(Recogniser *r, const Asked *asked, const int32_t *hint, size_t hints, const float *samples,
                        size_t count) {
  struct whisper_full_params params = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
  params.greedy.best_of = 1;
  if (hints) {
    params.prompt_tokens = hint;
    params.prompt_n_tokens = (int)hints;
  }
  params.n_threads = asked->threads;
  params.max_tokens = asked->max_tokens;
  params.language = asked->language < 0 ? NULL : whisper_lang_str(asked->language);
  params.detect_language = asked->detect != 0;
  params.token_timestamps = true;
  params.split_on_word = true;
  params.no_context = true;
  params.temperature = 0;
  params.temperature_inc = 0;
  params.suppress_nst = false;
  params.print_progress = false;
  params.print_realtime = false;
  params.print_special = false;
  params.print_timestamps = false;
  params.abort_callback = stopped;
  params.abort_callback_user_data = r;
  params.progress_callback = reached;
  params.progress_callback_user_data = r;
  atomic_store(&r->percent, 0);
  atomic_store(&r->polls, 0);
  return whisper_full_with_state(r->context, r->state, params, samples, (int)count);
}

int32_t nz_whisper_heard_language(Recogniser *r) { return whisper_full_lang_id_from_state(r->state); }
int32_t nz_whisper_segments(Recogniser *r) { return whisper_full_n_segments_from_state(r->state); }
int32_t nz_whisper_tokens(Recogniser *r, int32_t segment) { return whisper_full_n_tokens_from_state(r->state, segment); }
float nz_whisper_no_speech(Recogniser *r, int32_t segment) {
  return whisper_full_get_segment_no_speech_prob_from_state(r->state, segment);
}

Token nz_whisper_token(Recogniser *r, int32_t segment, int32_t index) {
  whisper_token_data data = whisper_full_get_token_data_from_state(r->state, segment, index);
  return (Token){.id = data.id, .p = data.p, .plog = data.plog, .t0 = data.t0, .t1 = data.t1};
}

/// How long the text is, of which as much as there is room for is in `out`; -1 without a text.
static int64_t give(const char *text, uint8_t *out, size_t room) {
  if (!text) return -1;
  size_t length = strlen(text);
  memcpy(out, text, length < room ? length : room);
  return (int64_t)length;
}

int64_t nz_whisper_token_text(Recogniser *r, int32_t segment, int32_t index, uint8_t *out, size_t room) {
  return give(whisper_full_get_token_text_from_state(r->context, r->state, segment, index), out, room);
}

int64_t nz_whisper_segment_text(Recogniser *r, int32_t segment, uint8_t *out, size_t room) {
  return give(whisper_full_get_segment_text_from_state(r->state, segment), out, room);
}

int32_t nz_whisper_languages(void) { return whisper_lang_max_id() + 1; }
int32_t nz_whisper_language_id(const char *code) { return whisper_lang_id(code); }
int64_t nz_whisper_language_code(int32_t id, uint8_t *out, size_t room) { return give(whisper_lang_str(id), out, room); }

/// The logit of each language after the pass that detected one; false without such a pass.
bool nz_whisper_language_logits(Recogniser *r, float *out, size_t count) {
  const float *logits = whisper_get_logits_from_state(r->state);
  if (!logits) return false;
  for (size_t id = 0; id < count; id++) out[id] = logits[whisper_token_lang(r->context, (int)id)];
  return true;
}

/// The likeliest language of the samples and how likely each is; below zero when it cannot be told.
int32_t nz_whisper_hears(Recogniser *r, const float *samples, size_t count, int32_t threads, float *chances, size_t languages) {
  if (languages < (size_t)whisper_lang_max_id() + 1) return -1;
  if (whisper_pcm_to_mel_with_state(r->context, r->state, samples, (int)count, threads) != 0) return -1;
  return whisper_lang_auto_detect_with_state(r->context, r->state, 0, threads, chances);
}

struct whisper_vad_context *nz_voice_open(const char *model, int32_t threads) {
  struct whisper_vad_context_params params = whisper_vad_default_context_params();
  params.n_threads = threads;
  params.use_gpu = false;
  return whisper_vad_init_from_file_with_params(model, params);
}

void nz_voice_close(struct whisper_vad_context *voice) { whisper_vad_free(voice); }

struct whisper_vad_segments *nz_voice_segments(struct whisper_vad_context *voice, int32_t pad_ms, int32_t min_silence_ms,
                                               const float *samples, size_t count) {
  struct whisper_vad_params params = whisper_vad_default_params();
  params.speech_pad_ms = pad_ms;
  params.min_silence_duration_ms = min_silence_ms;
  return whisper_vad_segments_from_samples(voice, params, samples, (int)count);
}

int32_t nz_voice_count(struct whisper_vad_segments *segments) { return whisper_vad_segments_n_segments(segments); }
float nz_voice_start(struct whisper_vad_segments *segments, int32_t i) {
  return whisper_vad_segments_get_segment_t0(segments, i);
}
float nz_voice_end(struct whisper_vad_segments *segments, int32_t i) {
  return whisper_vad_segments_get_segment_t1(segments, i);
}
void nz_voice_free(struct whisper_vad_segments *segments) { whisper_vad_free_segments(segments); }
