#define __STDC_WANT_LIB_EXT1__ 1
#include "nz_bytes.h"

#include <stdlib.h>
#include <string.h>

nz_bytes *nz_bytes_of(const void *data, size_t len) {
  nz_bytes *b = malloc(sizeof *b + len);
  if (!b) return NULL;
  b->len = len;
  if (len) memcpy(b->data, data, len);
  return b;
}

uint64_t nz_bytes_len(const nz_bytes *b) { return b->len; }

void nz_bytes_take(nz_bytes *b, uint8_t *out, size_t cap) {
  size_t n = b->len < cap ? b->len : cap;
  if (n) memcpy(out, b->data, n);
  if (b->len) memset_s(b->data, b->len, 0, b->len);
  free(b);
}
