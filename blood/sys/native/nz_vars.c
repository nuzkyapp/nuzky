#include <stdlib.h>
#include <string.h>

#include "nz_bytes.h"

extern char **environ;

nz_bytes *nz_vars_get(const char *name) {
  const char *value = getenv(name);
  return value ? nz_bytes_of(value, strlen(value)) : NULL;
}

/* Every NAME=value, each ended by a NUL. */
nz_bytes *nz_vars_all(void) {
  size_t len = 0;
  for (char **at = environ; *at; at++) len += strlen(*at) + 1;
  nz_bytes *all = malloc(sizeof *all + len);
  if (!all) return NULL;
  all->len = 0;
  for (char **at = environ; *at; at++) {
    size_t n = strlen(*at) + 1;
    memcpy(all->data + all->len, *at, n);
    all->len += n;
  }
  return all;
}
