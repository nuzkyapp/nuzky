#include <pthread.h>
#include <stdlib.h>
#include <string.h>

#include "nz_bytes.h"

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static uint8_t *held;
static size_t held_len;
static int32_t shown;

/* Appends the bytes to those held. */
int32_t nz_notices_push(const uint8_t *bytes, size_t len) {
  pthread_mutex_lock(&lock);
  uint8_t *more = realloc(held, held_len + len);
  if (more) {
    held = more;
    memcpy(held + held_len, bytes, len);
    held_len += len;
  }
  pthread_mutex_unlock(&lock);
  return more ? 0 : -1;
}

nz_bytes *nz_notices_take(void) {
  pthread_mutex_lock(&lock);
  nz_bytes *all = nz_bytes_of(held, held_len);
  if (all) {
    free(held);
    held = NULL;
    held_len = 0;
  }
  pthread_mutex_unlock(&lock);
  return all;
}

void nz_notices_show(void) {
  pthread_mutex_lock(&lock);
  shown = 1;
  pthread_mutex_unlock(&lock);
}

int32_t nz_notices_shown(void) {
  pthread_mutex_lock(&lock);
  int32_t is = shown;
  pthread_mutex_unlock(&lock);
  return is;
}
