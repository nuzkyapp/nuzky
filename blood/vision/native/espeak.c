#ifdef _WIN32
#include <windows.h>
#define NOWHERE "NUL"
#else
#include <pthread.h>
#define NOWHERE "/dev/null"
#endif
#include <espeak-ng/speak_lib.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

// eSpeak NG keeps everything in globals, so one thread at a time is in here.
#ifdef _WIN32
static SRWLOCK reading = SRWLOCK_INIT;
static void lock(void) { AcquireSRWLockExclusive(&reading); }
static void unlock(void) { ReleaseSRWLockExclusive(&reading); }
#else
static pthread_mutex_t reading = PTHREAD_MUTEX_INITIALIZER;
static void lock(void) { pthread_mutex_lock(&reading); }
static void unlock(void) { pthread_mutex_unlock(&reading); }
#endif

static char data_now[4096], voice_now[64];
static FILE *nowhere;
static uint8_t *said;
static int32_t *at;
static size_t room, space, length, words;

static int phonemes_of(const char *clause) {
  for (const char *c = clause; *c; c++, length++)
    if (length < room) said[length] = (uint8_t)*c;
  if (length < room) said[length] = '\n';
  length++;
  return 0;
}

static int sound_of(short *samples, int count, espeak_EVENT *event) {
  (void)samples;
  (void)count;
  for (; event->type != espeakEVENT_LIST_TERMINATED; event++) {
    if (event->type != espeakEVENT_WORD) continue;
    if (2 * words + 1 < space) {
      at[2 * words] = event->text_position;
      at[2 * words + 1] = event->length;
    }
    words++;
  }
  return 0;
}

static int32_t started(const char *data) {
  if (!strcmp(data, data_now)) return 0;
  if (strlen(data) >= sizeof data_now) return -1;
  if (*data_now) espeak_Terminate();
  *data_now = *voice_now = 0;
  if (espeak_Initialize(AUDIO_OUTPUT_RETRIEVAL, 0, data, espeakINITIALIZE_DONT_EXIT) < 0) return -1;
  strcpy(data_now, data);
  if (!nowhere) nowhere = fopen(NOWHERE, "w");
  espeak_SetSynthCallback(sound_of);
  // International letters, those of one phoneme joined by ^. Without a stream they would go to the terminal.
  espeak_SetPhonemeTrace(espeakPHONEMES_IPA | espeakPHONEMES_TIE | '^' << 8, nowhere);
  espeak_SetPhonemeCallback(phonemes_of);
  return nowhere ? 0 : -1;
}

/// The phonemes of `text` as a voice of the language `voice` says it, a line for each clause and a space before each word but its first, and for each of these words
/// its place, counted in characters from 1, and its length. `found` gets how many bytes and numbers there are, also when
/// they do not fit. Negative: -1 for data that cannot be read, -2 for an unknown voice, -3 for a text it does not take.
int32_t nz_espeak_read(const char *data, const char *voice, const char *text, uint8_t *phonemes, size_t bytes, int32_t *places, size_t numbers, uint64_t *found) {
  lock();
  int32_t code = started(data);
  if (!code && strcmp(voice, voice_now)) {
    *voice_now = 0;
    // By its language: a name is looked for as a file, which some systems find whatever its capitals are.
    espeak_VOICE wanted = {.languages = voice};
    if (strlen(voice) >= sizeof voice_now || espeak_SetVoiceByProperties(&wanted) != EE_OK) code = -2;
    else strcpy(voice_now, voice);
  }
  if (!code) {
    said = phonemes;
    room = bytes;
    at = places;
    space = numbers;
    length = words = 0;
    if (espeak_Synth(text, strlen(text) + 1, 0, POS_CHARACTER, 0, espeakCHARS_UTF8, NULL, NULL) != EE_OK) code = -3;
    found[0] = length;
    found[1] = 2 * words;
  }
  unlock();
  return code;
}
